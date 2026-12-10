//! Turning hits into the three lists, and printing them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::Serialize;

use crate::config::EmptySeverity;
use crate::envfile::File;
use crate::scan::ScanResult;

/// Where a variable is used in code.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Occurrence {
    pub file: String,
    pub line: u32,
}

/// Used in code, absent from the env example file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MissingVar {
    pub name: String,
    pub occurrences: Vec<Occurrence>,
}

/// Declared in an env file with no value, which fails at runtime the same way
/// a missing one does.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct EmptyVar {
    pub name: String,
    /// The env file that declares it.
    pub file: String,
    pub line: u32,
}

/// In the env example file, never used in code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UnusedVar {
    pub name: String,
    /// The env file that declares it.
    pub file: String,
    pub line: u32,
}

/// An access envdoctor cannot resolve statically.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DynamicAccess {
    pub file: String,
    pub line: u32,
    pub expression: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Report {
    pub root: String,
    /// Every env file compared against, in the order they were given.
    pub env_files: Vec<String>,
    pub env_file: String,
    /// `auto`, `flag` or `config`.
    pub env_file_source: String,
    /// Other candidate env files that exist and were not used.
    pub other_env_files: Vec<String>,
    /// Warnings about files that could not be read or parsed fail the run.
    pub strict: bool,
    /// What an empty declaration does: fail the run, or only warn.
    pub empty_severity: EmptySeverity,
    pub files_scanned: usize,
    pub missing: Vec<MissingVar>,
    pub empty: Vec<EmptyVar>,
    pub unused: Vec<UnusedVar>,
    pub dynamic: Vec<DynamicAccess>,
    pub warnings: Vec<String>,
}

/// Compare what the code uses with what the env file declares.
pub fn build(
    root: &Path,
    env_files: &[File],
    env_file_source: &str,
    other_env_files: Vec<String>,
    scan: &ScanResult,
    strict: bool,
    empty_severity: EmptySeverity,
) -> Report {
    let declared = declared_names(env_files);
    let used = collect_used(scan);
    let (covered, unmatched) = match_prefixes(scan, &declared);

    let mut missing = find_missing(&used, &declared);
    missing.extend(unmatched);
    missing.sort_by(|left, right| left.name.cmp(&right.name));

    Report {
        root: root.display().to_string(),
        env_file: file_names(env_files).join(", "),
        env_files: file_names(env_files),
        env_file_source: env_file_source.to_string(),
        other_env_files,
        strict,
        empty_severity,
        files_scanned: scan.files_scanned,
        missing,
        empty: find_empty(env_files),
        unused: find_unused(env_files, &used, &covered),
        dynamic: collect_dynamic(scan),
        warnings: scan.warnings.clone(),
    }
}

/// Every name declared in any of the env files.
fn declared_names(env_files: &[File]) -> BTreeSet<String> {
    let mut declared = BTreeSet::new();
    for file in env_files {
        for entry in &file.entries {
            declared.insert(entry.name.clone());
        }
    }
    declared
}

/// The env file paths, in the order they were given.
fn file_names(env_files: &[File]) -> Vec<String> {
    let mut names = Vec::new();
    for file in env_files {
        names.push(file.name.clone());
    }
    names
}

/// One entry per variable name, holding every place it is used.
fn collect_used(scan: &ScanResult) -> BTreeMap<String, BTreeSet<Occurrence>> {
    let mut used: BTreeMap<String, BTreeSet<Occurrence>> = BTreeMap::new();
    for hit in &scan.env {
        let place = Occurrence {
            file: hit.file.clone(),
            line: hit.line,
        };
        used.entry(hit.name.clone()).or_default().insert(place);
    }
    used
}

fn find_missing(
    used: &BTreeMap<String, BTreeSet<Occurrence>>,
    declared: &BTreeSet<String>,
) -> Vec<MissingVar> {
    let mut missing = Vec::new();
    for (name, places) in used {
        if declared.contains(name) {
            continue;
        }
        let mut occurrences = Vec::new();
        for place in places {
            occurrences.push(place.clone());
        }
        missing.push(MissingVar {
            name: name.clone(),
            occurrences,
        });
    }
    missing
}

fn find_unused(
    env_files: &[File],
    used: &BTreeMap<String, BTreeSet<Occurrence>>,
    covered: &BTreeSet<String>,
) -> Vec<UnusedVar> {
    let mut unused = Vec::new();
    for file in env_files {
        for entry in &file.entries {
            // An empty declaration is already reported in EMPTY.
            if entry.empty || used.contains_key(&entry.name) || covered.contains(&entry.name) {
                continue;
            }
            unused.push(UnusedVar {
                name: entry.name.clone(),
                file: file.name.clone(),
                line: entry.line,
            });
        }
    }
    unused
}

/// Names declared with no value, one entry per declaration.
fn find_empty(env_files: &[File]) -> Vec<EmptyVar> {
    let mut empty = Vec::new();
    for file in env_files {
        for entry in &file.entries {
            if !entry.empty {
                continue;
            }
            empty.push(EmptyVar {
                name: entry.name.clone(),
                file: file.name.clone(),
                line: entry.line,
            });
        }
    }
    empty
}

/// A template key covers every declared name with its prefix. A prefix that
/// matches nothing is a use envdoctor cannot satisfy, so it is reported.
fn match_prefixes(
    scan: &ScanResult,
    declared: &BTreeSet<String>,
) -> (BTreeSet<String>, Vec<MissingVar>) {
    let mut covered = BTreeSet::new();
    let mut unmatched = Vec::new();
    let mut seen = BTreeSet::new();
    for hit in &scan.prefixes {
        if !seen.insert((hit.file.clone(), hit.line, hit.prefix.clone())) {
            continue;
        }
        let mut found = false;
        for name in declared {
            if name.starts_with(&hit.prefix) {
                covered.insert(name.clone());
                found = true;
            }
        }
        if !found {
            unmatched.push(MissingVar {
                name: format!("{}*", hit.prefix),
                occurrences: vec![Occurrence {
                    file: hit.file.clone(),
                    line: hit.line,
                }],
            });
        }
    }
    (covered, unmatched)
}

/// One entry per place, in file then line order.
fn collect_dynamic(scan: &ScanResult) -> Vec<DynamicAccess> {
    let mut seen = BTreeSet::new();
    let mut dynamic = Vec::new();
    for hit in &scan.dynamic {
        let key = (hit.file.clone(), hit.line, hit.expression.clone());
        if !seen.insert(key) {
            continue;
        }
        dynamic.push(DynamicAccess {
            file: hit.file.clone(),
            line: hit.line,
            expression: hit.expression.clone(),
            reason: hit.reason.clone(),
        });
    }
    dynamic.sort_by(|left, right| (&left.file, left.line).cmp(&(&right.file, right.line)));
    dynamic
}

impl Report {
    /// 0 when nothing needs fixing, 1 when something does. This is the CI gate.
    /// In strict mode a warning means the scan did not finish, which fails too.
    /// An empty declaration only fails while `empty_severity` is `fail`.
    pub fn exit_code(&self) -> u8 {
        if self.strict && !self.warnings.is_empty() {
            return crate::EXIT_MISSING;
        }
        if !self.missing.is_empty() {
            return crate::EXIT_MISSING;
        }
        if !self.empty.is_empty() && self.empty_severity == EmptySeverity::Fail {
            return crate::EXIT_MISSING;
        }
        crate::EXIT_OK
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("report is always serializable")
    }

    pub fn render(&self) -> String {
        let mut out = String::new();
        out.push_str(&self.render_header());
        out.push_str(&self.render_missing());
        out.push_str(&self.render_empty());
        out.push_str(&self.render_unused());
        out.push_str(&self.render_dynamic());
        out.push_str(&self.render_footer());
        out
    }

    fn render_header(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("envdoctor {}\n\n", env!("CARGO_PKG_VERSION")));
        out.push_str(&format!("root        {}\n", self.root));

        let source = match self.env_file_source.as_str() {
            "flag" => "set with --env-file",
            "config" => "set in envdoctor.config.json",
            _ => "auto-detected",
        };
        let label = if self.env_files.len() > 1 { "env files" } else { "env file" };
        out.push_str(&format!("{label:<12}{} ({source})\n", self.env_file));
        if !self.other_env_files.is_empty() {
            out.push_str(&format!(
                "also found  {} (not used)\n",
                self.other_env_files.join(", ")
            ));
        }
        out.push_str(&format!("scanned     {} JS/TS files\n", self.files_scanned));
        out
    }

    fn render_missing(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "\nMISSING ({})  used in code, not in {}\n",
            self.missing.len(),
            self.env_file
        ));
        if self.missing.is_empty() {
            out.push_str("  none\n");
            return out;
        }
        for var in &self.missing {
            out.push_str(&format!("  {}\n", var.name));
            for place in &var.occurrences {
                out.push_str(&format!("    {}:{}\n", place.file, place.line));
            }
        }
        out
    }

    fn render_empty(&self) -> String {
        let mut out = String::new();
        let note = if self.empty_severity == EmptySeverity::Warn {
            "  (warning only)"
        } else {
            ""
        };
        out.push_str(&format!(
            "\nEMPTY ({})  declared with no value in {}{}\n",
            self.empty.len(),
            self.env_file,
            note
        ));
        if self.empty.is_empty() {
            out.push_str("  none\n");
            return out;
        }
        for var in &self.empty {
            out.push_str(&format!("  {}  ({}:{})\n", var.name, var.file, var.line));
        }
        out
    }

    fn render_unused(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "\nUNUSED ({})  in {}, never used in code\n",
            self.unused.len(),
            self.env_file
        ));
        if self.unused.is_empty() {
            out.push_str("  none\n");
            return out;
        }
        for var in &self.unused {
            out.push_str(&format!("  {}  ({}:{})\n", var.name, var.file, var.line));
        }
        out
    }

    fn render_dynamic(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "\nDYNAMIC ({})  cannot be verified\n",
            self.dynamic.len()
        ));
        if self.dynamic.is_empty() {
            out.push_str("  none\n");
            return out;
        }
        for access in &self.dynamic {
            out.push_str(&format!(
                "  {}:{}  {}  ({})\n",
                access.file, access.line, access.expression, access.reason
            ));
        }
        out
    }

    fn render_footer(&self) -> String {
        let mut out = String::new();
        for warning in &self.warnings {
            out.push_str(&format!("\nwarning: {warning}"));
        }
        if !self.warnings.is_empty() {
            out.push('\n');
        }
        out.push('\n');

        if self.missing.is_empty() {
            out.push_str("No missing environment variables.\n");
        } else if self.missing.len() == 1 {
            out.push_str(&format!(
                "1 missing environment variable. Add it to {}.\n",
                self.env_file
            ));
        } else {
            out.push_str(&format!(
                "{} missing environment variables. Add them to {}.\n",
                self.missing.len(),
                self.env_file
            ));
        }

        if !self.empty.is_empty() {
            let note = match self.empty_severity {
                EmptySeverity::Fail => "",
                EmptySeverity::Warn => " (warning only, the run still passes)",
            };
            if self.empty.len() == 1 {
                out.push_str(&format!(
                    "1 empty environment variable{note}. Fill it in {}.\n",
                    self.env_file
                ));
            } else {
                out.push_str(&format!(
                    "{} empty environment variables{note}. Fill them in {}.\n",
                    self.empty.len(),
                    self.env_file
                ));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::envfile::Entry;
    use crate::scan::{DynamicHit, EnvHit};

    fn entries(pairs: &[(&str, u32)]) -> Vec<Entry> {
        let mut out = Vec::new();
        for (name, line) in pairs {
            out.push(Entry {
                name: (*name).to_string(),
                line: *line,
                empty: false,
            });
        }
        out
    }

    fn scan_of(env: &[(&str, &str, u32)], dynamic: &[(&str, u32, &str)]) -> ScanResult {
        let mut result = ScanResult {
            files_scanned: 3,
            ..ScanResult::default()
        };
        for (name, file, line) in env {
            result.env.push(EnvHit {
                file: (*file).to_string(),
                line: *line,
                name: (*name).to_string(),
            });
        }
        for (file, line, expression) in dynamic {
            result.dynamic.push(DynamicHit {
                file: (*file).to_string(),
                line: *line,
                expression: (*expression).to_string(),
                reason: "computed key, not a string literal".to_string(),
            });
        }
        result
    }

    fn report(entries: &[Entry], scan: &ScanResult) -> Report {
        report_with(entries, scan, EmptySeverity::Fail)
    }

    fn report_with(entries: &[Entry], scan: &ScanResult, empty_severity: EmptySeverity) -> Report {
        let files = vec![File {
            name: ".env.example".to_string(),
            entries: entries.to_vec(),
        }];
        build(
            Path::new("."),
            &files,
            "auto",
            Vec::new(),
            scan,
            false,
            empty_severity,
        )
    }

    #[test]
    fn splits_used_and_declared_into_the_three_lists() {
        let declared = entries(&[("API_URL", 1), ("LEGACY_FLAG", 2), ("PORT", 3)]);
        let scan = scan_of(
            &[("API_URL", "src/a.ts", 3), ("STRIPE_KEY", "src/b.ts", 7)],
            &[("src/c.ts", 9, "name")],
        );
        let report = report(&declared, &scan);

        assert_eq!(report.missing.len(), 1);
        assert_eq!(report.missing[0].name, "STRIPE_KEY");
        assert_eq!(
            report.missing[0].occurrences,
            vec![Occurrence {
                file: "src/b.ts".into(),
                line: 7
            }]
        );

        assert_eq!(report.unused.len(), 2);
        assert_eq!(report.unused[0].name, "LEGACY_FLAG");
        assert_eq!(report.unused[0].line, 2);
        assert_eq!(report.unused[1].name, "PORT");

        assert_eq!(report.dynamic.len(), 1);
        assert_eq!(report.dynamic[0].expression, "name");
    }

    #[test]
    fn groups_repeated_uses_and_sorts_them() {
        let scan = scan_of(
            &[
                ("KEY", "src/b.ts", 9),
                ("KEY", "src/a.ts", 4),
                ("KEY", "src/a.ts", 4),
            ],
            &[],
        );
        let report = report(&entries(&[]), &scan);
        assert_eq!(report.missing[0].occurrences.len(), 2);
        assert_eq!(report.missing[0].occurrences[0].file, "src/a.ts");
        assert_eq!(report.missing[0].occurrences[1].file, "src/b.ts");
    }

    fn scan_with_prefixes(env: &[(&str, &str, u32)], prefixes: &[(&str, u32, &str)]) -> ScanResult {
        let mut result = scan_of(env, &[]);
        for (file, line, prefix) in prefixes {
            result.prefixes.push(crate::scan::PrefixHit {
                file: (*file).to_string(),
                line: *line,
                prefix: (*prefix).to_string(),
            });
        }
        result
    }

    #[test]
    fn a_key_declared_with_an_empty_value_is_reported() {
        let declared = vec![
            Entry {
                name: "STRIPE_SECRET_KEY".into(),
                line: 4,
                empty: true,
            },
            Entry {
                name: "USED".into(),
                line: 1,
                empty: false,
            },
        ];
        let scan = scan_of(
            &[("STRIPE_SECRET_KEY", "src/a.ts", 3), ("USED", "src/a.ts", 1)],
            &[],
        );
        let report = report(&declared, &scan);

        assert!(report.missing.is_empty(), "{:?}", report.missing);
        assert_eq!(report.empty.len(), 1, "{:?}", report.empty);
        assert_eq!(report.empty[0].name, "STRIPE_SECRET_KEY");
        assert_eq!(report.empty[0].file, ".env.example");
        assert_eq!(report.empty[0].line, 4);
        assert_eq!(report.exit_code(), 1);
        assert!(report.render().contains("EMPTY (1)"));
    }

    #[test]
    fn an_empty_key_only_warns_when_the_severity_is_warn() {
        let declared = vec![
            Entry {
                name: "STRIPE_SECRET_KEY".into(),
                line: 4,
                empty: true,
            },
            Entry {
                name: "USED".into(),
                line: 1,
                empty: false,
            },
        ];
        let scan = scan_of(
            &[("STRIPE_SECRET_KEY", "src/a.ts", 3), ("USED", "src/a.ts", 1)],
            &[],
        );
        let report = report_with(&declared, &scan, EmptySeverity::Warn);

        assert_eq!(report.empty.len(), 1, "{:?}", report.empty);
        assert_eq!(report.exit_code(), 0, "a warned empty key must not fail");
        let text = report.render();
        assert!(text.contains("EMPTY (1)"), "{text}");
        assert!(text.contains("warning only"), "{text}");
        assert!(
            text.contains("Fill it in .env.example."),
            "{text}"
        );

        let json: serde_json::Value = serde_json::from_str(&report.to_json()).unwrap();
        assert_eq!(json["empty_severity"], "warn");
        assert_eq!(json["empty"][0]["name"], "STRIPE_SECRET_KEY");
    }

    #[test]
    fn the_default_severity_is_fail_in_json() {
        let report = report(&entries(&[("USED", 1)]), &scan_of(&[], &[]));
        let json: serde_json::Value = serde_json::from_str(&report.to_json()).unwrap();
        assert_eq!(json["empty_severity"], "fail");
    }

    #[test]
    fn a_template_prefix_covers_the_declared_names_it_matches() {
        let scan = scan_with_prefixes(&[], &[("src/app.ts", 2, "PREFIX_")]);
        let report = report(
            &entries(&[("PREFIX_ONE", 1), ("PREFIX_TWO", 2), ("OTHER", 3)]),
            &scan,
        );
        assert!(report.missing.is_empty(), "{:?}", report.missing);
        assert_eq!(report.unused.len(), 1);
        assert_eq!(report.unused[0].name, "OTHER");
    }

    #[test]
    fn a_template_prefix_that_matches_nothing_is_reported() {
        let scan = scan_with_prefixes(&[], &[("src/app.ts", 2, "PREFIX_")]);
        let report = report(&entries(&[("OTHER", 1)]), &scan);
        assert_eq!(report.missing.len(), 1);
        assert_eq!(report.missing[0].name, "PREFIX_*");
        assert_eq!(
            report.missing[0].occurrences,
            vec![Occurrence {
                file: "src/app.ts".into(),
                line: 2
            }]
        );
        assert_eq!(report.exit_code(), 1);
    }

    #[test]
    fn exit_code_is_zero_when_nothing_is_missing() {
        let scan = scan_of(&[("API_URL", "src/a.ts", 1)], &[]);
        let report = report(&entries(&[("API_URL", 1), ("UNUSED_ONE", 2)]), &scan);
        assert!(report.missing.is_empty());
        assert_eq!(report.unused.len(), 1, "unused alone must not fail a build");
        assert_eq!(report.exit_code(), 0);
    }

    #[test]
    fn exit_code_is_one_when_something_is_missing() {
        let scan = scan_of(&[("STRIPE_KEY", "src/a.ts", 1)], &[]);
        let report = report(&entries(&[]), &scan);
        assert_eq!(report.exit_code(), 1);
    }

    #[test]
    fn exit_code_ignores_dynamic_access() {
        let scan = scan_of(&[], &[("src/a.ts", 1, "name")]);
        let report = report(&entries(&[("A", 1)]), &scan);
        assert_eq!(report.exit_code(), 0);
    }

    #[test]
    fn json_carries_the_three_lists_and_the_env_file() {
        let scan = scan_of(&[("STRIPE_KEY", "src/a.ts", 3)], &[("src/b.ts", 8, "name")]);
        let json = report(&entries(&[("OLD", 4)]), &scan).to_json();
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["env_file"], ".env.example");
        assert_eq!(value["env_file_source"], "auto");
        assert_eq!(value["missing"][0]["name"], "STRIPE_KEY");
        assert_eq!(value["missing"][0]["occurrences"][0]["line"], 3);
        assert_eq!(value["unused"][0]["name"], "OLD");
        assert_eq!(value["dynamic"][0]["expression"], "name");
        assert_eq!(value["files_scanned"], 3);
    }

    #[test]
    fn text_output_names_every_section() {
        let scan = scan_of(&[("STRIPE_KEY", "src/a.ts", 3)], &[]);
        let text = report(&entries(&[("OLD", 4)]), &scan).render();
        assert!(text.contains("MISSING (1)"));
        assert!(text.contains("src/a.ts:3"));
        assert!(text.contains("UNUSED (1)"));
        assert!(text.contains("DYNAMIC (0)"));
        assert!(text.contains("Add it to .env.example"));
    }
}
