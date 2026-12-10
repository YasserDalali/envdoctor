//! Walking the tree and reading JS/TS sources with the oxc parser.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use ignore::gitignore::{Gitignore, GitignoreBuilder};
use ignore::{Match, WalkBuilder};
use oxc_allocator::Allocator;
use oxc_ast::ast::*;
use oxc_ast_visit::walk::{walk_member_expression, walk_variable_declaration, walk_variable_declarator};
use oxc_ast_visit::Visit;
use oxc_parser::Parser;
use oxc_span::{GetSpan, SourceType, Span};

/// Directories that are never scanned, whatever the ignore files say.
pub const SKIP_DIRS: [&str; 5] = ["node_modules", "dist", "build", ".next", ".git"];

/// File extensions that get parsed.
pub const SOURCE_EXTS: [&str; 8] = ["js", "jsx", "ts", "tsx", "mjs", "cjs", "mts", "cts"];

/// One env variable found in code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvHit {
    pub file: String,
    pub line: u32,
    pub name: String,
}

/// One access that cannot be resolved statically.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DynamicHit {
    pub file: String,
    pub line: u32,
    /// The text inside the brackets, or `process.env` for a whole-object use.
    pub expression: String,
    pub reason: String,
}

/// A template key with a literal prefix, e.g. `` `PREFIX_${suffix}` ``.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrefixHit {
    pub file: String,
    pub line: u32,
    /// The literal text before the first interpolation, e.g. `PREFIX_`.
    pub prefix: String,
}

#[derive(Debug, Default, Clone)]
pub struct ScanResult {
    pub files_scanned: usize,
    pub env: Vec<EnvHit>,
    pub dynamic: Vec<DynamicHit>,
    /// Template keys that may read any name with the recorded prefix.
    pub prefixes: Vec<PrefixHit>,
    /// Files that could not be read or fully parsed.
    pub warnings: Vec<String>,
}

/// What one file turned up.
#[derive(Debug, Default, Clone)]
pub struct FileScan {
    pub env: Vec<EnvHit>,
    pub dynamic: Vec<DynamicHit>,
    pub prefixes: Vec<PrefixHit>,
    pub syntax_errors: usize,
}

/// Scan every JS/TS file under `root`.
pub fn scan_tree(root: &Path, ignore: &[String]) -> ScanResult {
    let mut result = ScanResult::default();
    let files = source_files(root, ignore, &mut result.warnings);

    for path in files {
        let file = relative_display(root, &path);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(err) => {
                result.warnings.push(format!("{file}: cannot read ({err})"));
                continue;
            }
        };

        let scan = scan_source(&file, &text);
        result.files_scanned += 1;
        if scan.syntax_errors > 0 {
            result.warnings.push(format!(
                "{file}: {} syntax error(s), results for this file may be incomplete",
                scan.syntax_errors
            ));
        }
        result.env.extend(scan.env);
        result.dynamic.extend(scan.dynamic);
        result.prefixes.extend(scan.prefixes);
    }

    result
}

/// Every source file under `root`, sorted.
fn source_files(root: &Path, ignore: &[String], warnings: &mut Vec<String>) -> Vec<PathBuf> {
    let rules = Ignores::new(ignore);
    let start = root.to_path_buf();

    let mut builder = WalkBuilder::new(root);
    builder
        .hidden(false)
        .parents(true)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .require_git(false)
        .follow_links(false);
    // Skipping during the walk means we never open those directories at all.
    builder.filter_entry(move |entry| keep_entry(entry, &start, &rules));

    let mut files = Vec::new();
    for item in builder.build() {
        let entry = match item {
            Ok(entry) => entry,
            Err(err) => {
                warnings.push(format!("cannot walk `{}`: {err}", root.display()));
                continue;
            }
        };
        let is_file = match entry.file_type() {
            Some(kind) => kind.is_file(),
            None => false,
        };
        if is_file && has_source_ext(entry.path()) {
            files.push(entry.path().to_path_buf());
        }
    }
    files.sort();
    files
}

/// Called by the walker for every file and directory.
fn keep_entry(entry: &ignore::DirEntry, root: &Path, rules: &Ignores) -> bool {
    if entry.depth() == 0 {
        return true;
    }

    let is_dir = match entry.file_type() {
        Some(kind) => kind.is_dir(),
        None => false,
    };
    if is_dir {
        let name = entry.file_name().to_string_lossy();
        if SKIP_DIRS.contains(&name.as_ref()) {
            return false;
        }
    }

    let relative = relative_display(root, entry.path());
    let ignored = if is_dir {
        rules.is_ignored_kind(&relative, true)
    } else {
        rules.is_ignored(&relative)
    };
    !ignored
}

fn has_source_ext(path: &Path) -> bool {
    let ext = match path.extension() {
        Some(ext) => ext,
        None => return false,
    };
    let ext = ext.to_string_lossy().to_ascii_lowercase();
    SOURCE_EXTS.contains(&ext.as_str())
}

/// Patterns from envdoctor.config.json, with the same syntax as a `.gitignore`
/// file: `fixtures`, `src/generated/`, `*.gen.ts`, `**/fixtures/**`.
struct Ignores {
    matcher: Gitignore,
}

impl Ignores {
    fn new(patterns: &[String]) -> Self {
        let mut builder = GitignoreBuilder::new("");
        for pattern in patterns {
            let text = pattern.trim();
            let text = text.strip_prefix("./").unwrap_or(text);
            if text.is_empty() {
                continue;
            }
            // A bad glob is dropped, as a bad line in a .gitignore file is.
            let _ = builder.add_line(None, text);
        }
        let matcher = builder.build().unwrap_or_else(|_| Gitignore::empty());
        Self { matcher }
    }

    fn is_ignored(&self, relative: &str) -> bool {
        self.is_ignored_kind(relative, false)
    }

    /// `matched_path_or_any_parents` is what makes a directory pattern like
    /// `fixtures` skip everything under it, at any depth.
    fn is_ignored_kind(&self, relative: &str, is_dir: bool) -> bool {
        if relative.is_empty() {
            return false;
        }
        matches!(
            self.matcher.matched_path_or_any_parents(relative, is_dir),
            Match::Ignore(_)
        )
    }
}

/// Names resolved in a first pass over the file, so a later read can follow
/// them wherever they are declared.
#[derive(Debug, Default)]
struct Bindings {
    /// `const key = "NAME"`: a string constant that may be used as a computed key.
    strings: BTreeMap<String, String>,
    /// `const env = process.env`: a local name for the env object itself.
    env_aliases: BTreeSet<String>,
    /// `import proc from "node:process"`: a local name for the process object.
    process_aliases: BTreeSet<String>,
}

impl Bindings {
    fn collect<'a>(program: &Program<'a>) -> Self {
        let mut bindings = Self::default();
        bindings.visit_program(program);
        bindings
    }

    /// True when this member is the env object itself: `process.env`,
    /// `import.meta.env`, or a local name bound to one of them.
    fn is_env_object(&self, member: &StaticMemberExpression) -> bool {
        if member.property.name.as_str() != "env" {
            return false;
        }
        match &member.object {
            Expression::Identifier(identifier) => {
                identifier.name.as_str() == "process"
                    || self.process_aliases.contains(identifier.name.as_str())
                    || self.env_aliases.contains(identifier.name.as_str())
            }
            // `globalThis.process.env.KEY`
            Expression::StaticMemberExpression(inner) => {
                inner.property.name.as_str() == "process"
                    && matches!(
                        &inner.object,
                        Expression::Identifier(identifier)
                            if identifier.name.as_str() == "globalThis"
                    )
            }
            Expression::ImportMeta(_) => true,
            _ => false,
        }
    }

    /// True when the expression is the env object itself, parentheses allowed.
    fn is_env_value(&self, expression: &Expression) -> bool {
        match expression.get_inner_expression() {
            Expression::Identifier(identifier) => {
                self.env_aliases.contains(identifier.name.as_str())
            }
            Expression::StaticMemberExpression(member) => self.is_env_object(member),
            _ => false,
        }
    }
}

impl<'a> Visit<'a> for Bindings {
    fn visit_variable_declaration(&mut self, declaration: &VariableDeclaration<'a>) {
        if declaration.kind == VariableDeclarationKind::Const {
            for declarator in &declaration.declarations {
                let (BindingPattern::BindingIdentifier(identifier), Some(init)) =
                    (&declarator.id, &declarator.init)
                else {
                    continue;
                };
                let name = identifier.name.as_str().to_string();
                if self.is_env_value(init) {
                    self.env_aliases.insert(name);
                    continue;
                }
                if let Expression::StringLiteral(literal) = init.get_inner_expression() {
                    if let Some(text) = literal.value.as_str() {
                        self.strings.insert(name, text.to_string());
                    }
                }
            }
        }
        walk_variable_declaration(self, declaration);
    }

    /// `import { env } from "node:process"` and `import proc from "node:process"`
    /// are two more ways to reach the same objects.
    fn visit_import_declaration(&mut self, declaration: &ImportDeclaration<'a>) {
        let Some(source) = declaration.source.value.as_str() else {
            return;
        };
        if source != "node:process" && source != "process" {
            return;
        }
        let Some(specifiers) = &declaration.specifiers else {
            return;
        };
        for specifier in specifiers {
            match specifier {
                ImportDeclarationSpecifier::ImportSpecifier(specifier) => {
                    if export_name(&specifier.imported) == "env" {
                        self.env_aliases
                            .insert(specifier.local.name.as_str().to_string());
                    }
                }
                ImportDeclarationSpecifier::ImportDefaultSpecifier(specifier) => {
                    self.process_aliases
                        .insert(specifier.local.name.as_str().to_string());
                }
                ImportDeclarationSpecifier::ImportNamespaceSpecifier(specifier) => {
                    self.process_aliases
                        .insert(specifier.local.name.as_str().to_string());
                }
            }
        }
    }
}

/// The text an import names, for `import { env }` and `import { "env" }`.
fn export_name<'a>(name: &'a ModuleExportName<'a>) -> &'a str {
    match name {
        ModuleExportName::IdentifierName(identifier) => identifier.name.as_str(),
        ModuleExportName::IdentifierReference(identifier) => identifier.name.as_str(),
        ModuleExportName::StringLiteral(literal) => literal.value.as_str().unwrap_or(""),
    }
}

/// Scan one file's text. `file` is only used to label the hits.
pub fn scan_source(file: &str, source: &str) -> FileScan {
    let allocator = Allocator::default();
    let source_type = SourceType::from_path(Path::new(file)).unwrap_or_else(|_| SourceType::tsx());
    let parsed = Parser::new(&allocator, source, source_type).parse();

    let mut finder = Finder::new(file, source, Bindings::collect(&parsed.program));
    finder.visit_program(&parsed.program);

    let mut scan = finder.scan;
    scan.syntax_errors = parsed.diagnostics.len();
    scan
}

/// The visitor that pulls env names out of the syntax tree. The lifetime is
/// forced by the parser: the tree borrows the file text, so we do too.
struct Finder<'a> {
    file: &'a str,
    source: &'a str,
    line_starts: Vec<u32>,
    /// Names collected before the walk, so a read can be resolved to a name.
    bindings: Bindings,
    /// Spans of `process.env` objects already explained by an enclosing access.
    done_spans: BTreeSet<(u32, u32)>,
    scan: FileScan,
}

impl<'a> Finder<'a> {
    fn new(file: &'a str, source: &'a str, bindings: Bindings) -> Self {
        let mut line_starts = vec![0];
        for (index, byte) in source.bytes().enumerate() {
            if byte == b'\n' {
                line_starts.push(index as u32 + 1);
            }
        }
        Self {
            file,
            source,
            line_starts,
            bindings,
            done_spans: BTreeSet::new(),
            scan: FileScan::default(),
        }
    }

    fn line_of(&self, offset: u32) -> u32 {
        match self.line_starts.binary_search(&offset) {
            Ok(index) => index as u32 + 1,
            Err(index) => index as u32,
        }
    }

    fn text_of(&self, span: Span) -> String {
        let start = span.start as usize;
        let end = (span.end as usize).min(self.source.len());
        match self.source.get(start..end) {
            Some(text) => text.trim().to_string(),
            None => String::new(),
        }
    }

    fn add_env(&mut self, name: &str, span: Span) {
        self.scan.env.push(EnvHit {
            file: self.file.to_string(),
            line: self.line_of(span.start),
            name: name.to_string(),
        });
    }

    fn add_prefix(&mut self, span: Span, prefix: &str) {
        self.scan.prefixes.push(PrefixHit {
            file: self.file.to_string(),
            line: self.line_of(span.start),
            prefix: prefix.to_string(),
        });
    }

    fn add_dynamic(&mut self, span: Span, expression: String, reason: &str) {
        self.scan.dynamic.push(DynamicHit {
            file: self.file.to_string(),
            line: self.line_of(span.start),
            expression,
            reason: reason.to_string(),
        });
    }

    fn check_static(&mut self, member: &StaticMemberExpression) {
        // `process.env` on its own, as in Object.keys(process.env).
        if self.bindings.is_env_object(member) {
            let key = (member.span.start, member.span.end);
            if !self.done_spans.contains(&key) {
                let text = self.text_of(member.span);
                self.add_dynamic(member.span, text, "the whole env object is used");
            }
            return;
        }

        if !self.bindings.is_env_value(&member.object) {
            return;
        }
        let name = member.property.name.as_str().to_string();
        self.add_env(&name, member.span);
        let object_span = member.object.span();
        self.done_spans.insert((object_span.start, object_span.end));
    }

    fn check_computed(&mut self, member: &ComputedMemberExpression) {
        if !self.bindings.is_env_value(&member.object) {
            return;
        }

        match member.expression.get_inner_expression() {
            Expression::StringLiteral(literal) => match literal.value.as_str() {
                Some(name) => self.add_env(name, member.span),
                None => self.add_dynamic(member.span, String::new(), "key has a lone surrogate"),
            },
            // `` process.env[`PREFIX_${x}`] ``: the literal part narrows the names it may read.
            Expression::TemplateLiteral(template) => self.check_template_key(member, template),
            // `process.env[key]` where `const key = "NAME"` in the same file.
            Expression::Identifier(identifier) => {
                match self.bindings.strings.get(identifier.name.as_str()) {
                    Some(name) => {
                        let name = name.clone();
                        self.add_env(&name, member.span);
                    }
                    None => {
                        let text = self.text_of(member.expression.span());
                        self.add_dynamic(member.span, text, "computed key, not a string literal");
                    }
                }
            }
            other => {
                let text = self.text_of(other.span());
                self.add_dynamic(member.span, text, "computed key, not a string literal");
            }
        }

        let object_span = member.object.span();
        self.done_spans.insert((object_span.start, object_span.end));
    }

    /// A template key is only as specific as its literal part: `PREFIX_` in
    /// `` `PREFIX_${suffix}` `` says every declared name with that prefix may be
    /// read. With no literal part at all there is nothing to check against.
    fn check_template_key(&mut self, member: &ComputedMemberExpression, template: &TemplateLiteral) {
        let literal = match template.quasis.first() {
            Some(element) => quasi_text(element).unwrap_or(""),
            None => "",
        };

        if template.expressions.is_empty() {
            if literal.is_empty() {
                let text = self.text_of(member.expression.span());
                self.add_dynamic(member.span, text, "computed key, not a string literal");
                return;
            }
            self.add_env(literal, member.span);
            return;
        }

        if literal.is_empty() {
            let text = self.text_of(member.expression.span());
            self.add_dynamic(member.span, text, "computed key, not a string literal");
            return;
        }
        self.add_prefix(member.span, literal);
    }

    /// `const env = process.env` binds the env object to a local name. The
    /// binding itself is not a use of the object, so it is not reported as one;
    /// the reads on that name are followed instead.
    fn check_alias(&mut self, declarator: &VariableDeclarator) {
        let Some(init) = &declarator.init else { return };
        if !matches!(&declarator.id, BindingPattern::BindingIdentifier(_)) {
            return;
        }
        if !self.bindings.is_env_value(init) {
            return;
        }
        let span = init.span();
        self.done_spans.insert((span.start, span.end));
    }

    fn check_destructuring(&mut self, declarator: &VariableDeclarator) {
        let pattern = match &declarator.id {
            BindingPattern::ObjectPattern(pattern) => pattern,
            _ => return,
        };
        let init = match &declarator.init {
            Some(init) => init,
            None => return,
        };
        if !self.bindings.is_env_value(init) {
            return;
        }

        for property in &pattern.properties {
            let name = match key_name(&property.key) {
                Some(name) => name,
                None => continue,
            };
            self.add_env(&name, property.span);
        }
        if let Some(rest) = &pattern.rest {
            // `const { A, ...rest } = process.env`: `rest` may read any name the
            // pattern does not list, so name the binding instead of saying
            // "dynamic" and leaving the reader to guess what it covers.
            let binding = match &rest.argument {
                BindingPattern::BindingIdentifier(identifier) => {
                    identifier.name.as_str().to_string()
                }
                _ => "…rest".to_string(),
            };
            self.add_dynamic(
                rest.span,
                binding,
                "rest destructuring, may read any other declared name",
            );
        }

        let init_span = init.span();
        self.done_spans.insert((init_span.start, init_span.end));
    }
}

impl<'a> Visit<'a> for Finder<'a> {
    fn visit_member_expression(&mut self, expression: &MemberExpression<'a>) {
        match expression {
            MemberExpression::StaticMemberExpression(member) => self.check_static(member),
            MemberExpression::ComputedMemberExpression(member) => self.check_computed(member),
            MemberExpression::PrivateFieldExpression(_) => {}
        }
        walk_member_expression(self, expression);
    }

    fn visit_variable_declarator(&mut self, declarator: &VariableDeclarator<'a>) {
        self.check_alias(declarator);
        self.check_destructuring(declarator);
        walk_variable_declarator(self, declarator);
    }

    /// A local name bound to the env object, used without a member read, is a
    /// whole-object use like `process.env` on its own.
    fn visit_identifier_reference(&mut self, identifier: &IdentifierReference<'a>) {
        let name = identifier.name.as_str();
        if !self.bindings.env_aliases.contains(name) {
            return;
        }
        if self
            .done_spans
            .contains(&(identifier.span.start, identifier.span.end))
        {
            return;
        }
        self.add_dynamic(identifier.span, name.to_string(), "the whole env object is used");
    }
}

/// The cooked text of a template chunk, falling back to the raw text when the
/// escape sequence is invalid.
fn quasi_text<'a>(element: &'a TemplateElement<'a>) -> Option<&'a str> {
    match element.value.cooked {
        Some(cooked) => cooked.as_str(),
        None => Some(element.value.raw.as_str()),
    }
}

fn key_name(key: &PropertyKey) -> Option<String> {
    match key {
        PropertyKey::StaticIdentifier(identifier) => Some(identifier.name.as_str().to_string()),
        PropertyKey::StaticStringLiteral(literal) => literal.value.as_str().map(str::to_string),
        _ => None,
    }
}

/// Path relative to the scan root, with forward slashes.
pub fn relative_display(root: &Path, path: &Path) -> String {
    let relative = match path.strip_prefix(root) {
        Ok(relative) => relative,
        Err(_) => path,
    };
    let mut text = String::new();
    for part in relative.components() {
        if !text.is_empty() {
            text.push('/');
        }
        text.push_str(&part.as_os_str().to_string_lossy());
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    fn scan(source: &str) -> FileScan {
        scan_source("src/app.ts", source)
    }

    fn names(scan: &FileScan) -> Vec<String> {
        let mut names = Vec::new();
        for hit in &scan.env {
            names.push(hit.name.clone());
        }
        names.sort();
        names
    }

    fn walked(dir: &TempDir, ignore: &[String]) -> Vec<String> {
        let mut warnings = Vec::new();
        let files = source_files(&dir.path, ignore, &mut warnings);
        let mut names = Vec::new();
        for path in files {
            names.push(relative_display(&dir.path, &path));
        }
        names.sort();
        names
    }

    #[test]
    fn detects_static_member_access() {
        let out = scan("const key = process.env.STRIPE_SECRET_KEY;\n");
        assert_eq!(names(&out), vec!["STRIPE_SECRET_KEY"]);
        assert_eq!(out.env[0].line, 1);
        assert_eq!(out.env[0].file, "src/app.ts");
    }

    #[test]
    fn detects_bracket_string_access() {
        let out = scan("const key = process.env[\"DATABASE_URL\"];\n");
        assert_eq!(names(&out), vec!["DATABASE_URL"]);
        assert!(out.dynamic.is_empty());
    }

    #[test]
    fn detects_import_meta_env() {
        let out = scan("const mode = import.meta.env.VITE_MODE;\n");
        assert_eq!(names(&out), vec!["VITE_MODE"]);
        assert!(out.dynamic.is_empty());
    }

    #[test]
    fn detects_global_this_process_env() {
        let out = scan("const key = globalThis.process.env.STRIPE_SECRET_KEY;\n");
        assert_eq!(names(&out), vec!["STRIPE_SECRET_KEY"]);
        assert!(out.dynamic.is_empty(), "{:?}", out.dynamic);
    }

    #[test]
    fn detects_a_renamed_process_import() {
        let out = scan("import proc from \"node:process\";\nconst key = proc.env.DATABASE_URL;\n");
        assert_eq!(names(&out), vec!["DATABASE_URL"]);
        assert!(out.dynamic.is_empty(), "{:?}", out.dynamic);
    }

    #[test]
    fn detects_an_env_import_from_node_process() {
        let out = scan("import { env } from \"node:process\";\nconst key = env.STRIPE_SECRET_KEY;\n");
        assert_eq!(names(&out), vec!["STRIPE_SECRET_KEY"]);
        assert!(out.dynamic.is_empty(), "{:?}", out.dynamic);
    }

    #[test]
    fn detects_a_renamed_env_import() {
        let out = scan(
            "import { env as processEnv } from \"node:process\";\nconst key = processEnv.REDIS_URL;\n",
        );
        assert_eq!(names(&out), vec!["REDIS_URL"]);
        assert!(out.dynamic.is_empty(), "{:?}", out.dynamic);
    }

    #[test]
    fn detects_destructuring_with_alias_and_default() {
        let out = scan("const { API_URL, PORT = 3000, STRIPE: stripeKey } = process.env;\n");
        assert_eq!(names(&out), vec!["API_URL", "PORT", "STRIPE"]);
        assert!(out.dynamic.is_empty(), "destructuring is fully static");
    }

    #[test]
    fn detects_destructuring_from_import_meta_env() {
        let out = scan("const { VITE_A, VITE_B } = import.meta.env;\n");
        assert_eq!(names(&out), vec!["VITE_A", "VITE_B"]);
    }

    #[test]
    fn names_the_rest_binding_of_a_destructuring() {
        let out = scan("const { STRIPE_SECRET_KEY, ...rest } = process.env;\n");
        assert_eq!(names(&out), vec!["STRIPE_SECRET_KEY"]);
        assert_eq!(out.dynamic.len(), 1, "{:?}", out.dynamic);
        assert_eq!(out.dynamic[0].expression, "rest");
        assert_eq!(out.dynamic[0].line, 1);
        assert!(
            out.dynamic[0].reason.contains("may read any other declared name"),
            "{:?}",
            out.dynamic[0].reason
        );
    }

    #[test]
    fn reports_computed_access_as_dynamic() {
        let out = scan("const value = process.env[name];\n");
        assert!(out.env.is_empty());
        assert_eq!(out.dynamic.len(), 1);
        assert_eq!(out.dynamic[0].expression, "name");
        assert_eq!(out.dynamic[0].line, 1);
    }

    #[test]
    fn resolves_a_computed_key_from_a_string_constant() {
        let out = scan(
            "const key = \"STRIPE_SECRET_KEY\";\nconst value = process.env[key];\n",
        );
        assert_eq!(names(&out), vec!["STRIPE_SECRET_KEY"]);
        assert!(out.dynamic.is_empty(), "{:?}", out.dynamic);
        assert_eq!(out.env[0].line, 2);
    }

    #[test]
    fn resolves_a_computed_key_through_a_type_assertion() {
        let out = scan("const key = \"DATABASE_URL\" as const;\nprocess.env[key];\n");
        assert_eq!(names(&out), vec!["DATABASE_URL"]);
        assert!(out.dynamic.is_empty(), "{:?}", out.dynamic);
    }

    #[test]
    fn keeps_a_computed_key_dynamic_when_the_constant_is_unknown() {
        let out = scan("const key = pickKey();\nprocess.env[key];\n");
        assert!(out.env.is_empty());
        assert_eq!(out.dynamic.len(), 1);
        assert_eq!(out.dynamic[0].expression, "key");
    }

    #[test]
    fn reads_the_literal_prefix_of_a_template_key() {
        let out = scan(
            "const suffix = process.env.STAGE;\nconst url = process.env[`PREFIX_${suffix}`];\n",
        );
        assert_eq!(names(&out), vec!["STAGE"]);
        assert_eq!(out.prefixes.len(), 1);
        assert_eq!(out.prefixes[0].prefix, "PREFIX_");
        assert_eq!(out.prefixes[0].line, 2);
        assert!(out.dynamic.is_empty(), "{:?}", out.dynamic);
    }

    #[test]
    fn keeps_a_template_with_no_literal_prefix_dynamic() {
        let out = scan("process.env[`${prefix}_KEY`];\n");
        assert!(out.prefixes.is_empty());
        assert_eq!(out.dynamic.len(), 1);
    }

    #[test]
    fn treats_a_template_without_expressions_as_a_plain_name() {
        let out = scan("process.env[`PLAIN_KEY`];\n");
        assert_eq!(names(&out), vec!["PLAIN_KEY"]);
        assert!(out.prefixes.is_empty());
        assert!(out.dynamic.is_empty(), "{:?}", out.dynamic);
    }

    #[test]
    fn follows_a_local_binding_of_the_env_object() {
        let out = scan("const env = process.env;\nconst key = env.STRIPE_SECRET_KEY;\n");
        assert_eq!(names(&out), vec!["STRIPE_SECRET_KEY"]);
        assert!(out.dynamic.is_empty(), "{:?}", out.dynamic);
        assert_eq!(out.env[0].line, 2);
    }

    #[test]
    fn follows_a_local_binding_through_destructuring() {
        let out = scan("const env = process.env;\nconst { API_URL } = env;\n");
        assert_eq!(names(&out), vec!["API_URL"]);
        assert!(out.dynamic.is_empty(), "{:?}", out.dynamic);
    }

    #[test]
    fn reports_a_whole_object_use_through_a_binding() {
        let out = scan("const env = process.env;\nconsole.log(env);\n");
        assert!(out.env.is_empty());
        assert_eq!(out.dynamic.len(), 1, "{:?}", out.dynamic);
        assert_eq!(out.dynamic[0].expression, "env");
        assert_eq!(out.dynamic[0].line, 2);
    }

    #[test]
    fn reports_bare_env_object_once() {
        let out = scan("console.log(process.env);\nconst x = { ...process.env };\n");
        assert!(out.env.is_empty());
        assert_eq!(out.dynamic.len(), 2, "{:?}", out.dynamic);
        assert_eq!(out.dynamic[0].expression, "process.env");
    }

    #[test]
    fn does_not_double_report_when_object_is_used_for_a_key() {
        let out = scan("const a = process.env.FOO;\n");
        assert_eq!(out.env.len(), 1);
        assert!(out.dynamic.is_empty());
    }

    #[test]
    fn detects_optional_chaining_and_nested_chains() {
        let out = scan("const a = process.env?.FOO;\nconst b = process.env.BAR.length;\n");
        assert_eq!(names(&out), vec!["BAR", "FOO"]);
    }

    #[test]
    fn tracks_line_numbers_across_multiple_lines() {
        let src = "// header\n\nfunction f() {\n  return process.env.THIRD;\n}\n";
        let out = scan(src);
        assert_eq!(out.env[0].line, 4);
    }

    #[test]
    fn parses_tsx_and_jsx_sources() {
        let out = scan_source(
            "src/App.tsx",
            "export const App = () => <div>{import.meta.env.VITE_TITLE}</div>;\n",
        );
        assert_eq!(names(&out), vec!["VITE_TITLE"]);
        assert_eq!(out.syntax_errors, 0);
    }

    #[test]
    fn ignores_unrelated_members() {
        let out = scan("const a = config.env.FOO;\nconst b = process.envx.BAR;\n");
        assert!(out.env.is_empty(), "{:?}", out.env);
    }

    #[test]
    fn walk_skips_the_built_in_directories() {
        let dir = TempDir::new("walk-skip");
        dir.write("src/keep.ts", "process.env.A");
        for skipped in SKIP_DIRS {
            dir.write(&format!("{skipped}/nested/drop.ts"), "process.env.B");
        }
        assert_eq!(walked(&dir, &[]), vec!["src/keep.ts"]);
    }

    #[test]
    fn walk_skips_gitignored_paths() {
        let dir = TempDir::new("walk-gitignore");
        dir.write(".gitignore", "generated/\n*.gen.ts\n");
        dir.write("src/keep.ts", "process.env.A");
        dir.write("generated/skip.ts", "process.env.B");
        dir.write("src/skip.gen.ts", "process.env.C");
        assert_eq!(walked(&dir, &[]), vec!["src/keep.ts"]);
    }

    #[test]
    fn walk_applies_extra_ignore_patterns() {
        let dir = TempDir::new("walk-extra");
        dir.write("src/keep.ts", "process.env.A");
        dir.write("fixtures/drop.ts", "process.env.B");
        dir.write("src/generated/drop.ts", "process.env.C");
        let ignore = vec!["fixtures".to_string(), "src/generated/".to_string()];
        assert_eq!(walked(&dir, &ignore), vec!["src/keep.ts"]);
    }

    #[test]
    fn ignore_patterns_match_directory_names_and_prefixes() {
        let rules = Ignores::new(&["fixtures".to_string(), "./src/gen/**".to_string()]);
        assert!(rules.is_ignored("fixtures/a.ts"));
        assert!(rules.is_ignored("src/gen/deep/a.ts"));
        assert!(rules.is_ignored("packages/app/fixtures/a.ts"));
        assert!(!rules.is_ignored("src/keep.ts"));
        assert!(!rules.is_ignored("src/generic.ts"));
    }

    #[test]
    fn ignore_patterns_are_gitignore_globs() {
        let rules = Ignores::new(&[
            "*.gen.ts".to_string(),
            "**/fixtures/**".to_string(),
            "src/generated".to_string(),
        ]);
        assert!(rules.is_ignored("src/api.gen.ts"));
        assert!(rules.is_ignored("packages/app/fixtures/a.ts"));
        assert!(rules.is_ignored("src/generated/drop.ts"));
        assert!(!rules.is_ignored("src/api.ts"));
        assert!(!rules.is_ignored("src/fixtures.ts"));
    }

    #[test]
    fn walk_applies_glob_ignore_patterns() {
        let dir = TempDir::new("walk-glob");
        dir.write("src/keep.ts", "process.env.A");
        dir.write("src/api.gen.ts", "process.env.B");
        dir.write("packages/app/fixtures/drop.ts", "process.env.C");
        let ignore = vec!["*.gen.ts".to_string(), "**/fixtures/**".to_string()];
        assert_eq!(walked(&dir, &ignore), vec!["src/keep.ts"]);
    }

    #[test]
    fn walk_only_picks_source_extensions() {
        let dir = TempDir::new("walk-ext");
        dir.write("src/a.ts", "process.env.A");
        dir.write("src/b.mjs", "process.env.B");
        dir.write("src/c.tsx", "process.env.C");
        dir.write("src/readme.md", "process.env.NOPE");
        dir.write("src/data.json", "{}");
        assert_eq!(walked(&dir, &[]), vec!["src/a.ts", "src/b.mjs", "src/c.tsx"]);
    }

    #[test]
    fn scan_tree_aggregates_hits_and_counts_files() {
        let dir = TempDir::new("tree-agg");
        dir.write("src/a.ts", "process.env.A;\n");
        dir.write("src/nested/b.js", "\nprocess.env[\"B\"];\n");
        let result = scan_tree(&dir.path, &[]);
        assert_eq!(result.files_scanned, 2);
        let mut names = Vec::new();
        for hit in &result.env {
            names.push(hit.name.clone());
        }
        names.sort();
        assert_eq!(names, vec!["A", "B"]);
        assert!(result.warnings.is_empty());
    }
}
