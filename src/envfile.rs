//! Finding and parsing the env example file.

use std::path::{Path, PathBuf};

/// Candidate names, in the order they are checked. The first match wins, so the
/// choice is deterministic when a repo carries more than one.
pub const CANDIDATES: [&str; 7] = [
    ".env.example",
    ".env.sample",
    ".env.template",
    ".env.dist",
    "env.example",
    ".env.local.example",
    ".env.development.example",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub path: PathBuf,
    /// File name as found, e.g. `.env.example`.
    pub name: String,
    /// The other candidate files that also exist, in candidate order.
    pub others: Vec<String>,
}

/// Pick the env example file in `root`, if any candidate exists.
pub fn detect(root: &Path) -> Option<Choice> {
    let mut found: Vec<&str> = Vec::new();
    for name in CANDIDATES {
        if root.join(name).is_file() {
            found.push(name);
        }
    }

    let first = *found.first()?;
    let mut others = Vec::new();
    for name in &found[1..] {
        others.push((*name).to_string());
    }
    Some(Choice {
        path: root.join(first),
        name: first.to_string(),
        others,
    })
}

/// One env example file and the keys it declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    /// Path as displayed, relative to the scan root.
    pub name: String,
    pub entries: Vec<Entry>,
}

/// One `KEY=value` line of an env file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    /// 1-based line number in the env file.
    pub line: u32,
    /// The key is declared with nothing after the `=`.
    pub empty: bool,
}

/// Parse an env file into its keys. Values are ignored: envdoctor only cares
/// which names exist. Comments, blank lines, `export ` prefixes and repeated
/// keys are handled; the first occurrence of a key wins.
pub fn parse(text: &str) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    for (idx, raw) in text.lines().enumerate() {
        let line = idx as u32 + 1;
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let body = trimmed
            .strip_prefix("export ")
            .or_else(|| trimmed.strip_prefix("export\t"))
            .unwrap_or(trimmed)
            .trim_start();

        let Some(eq) = body.find('=') else { continue };
        let name = body[..eq].trim();
        if name.is_empty() || !is_valid_name(name) {
            continue;
        }
        let mut seen = false;
        for entry in &out {
            if entry.name == name {
                seen = true;
            }
        }
        if seen {
            continue;
        }
        out.push(Entry {
            name: name.to_string(),
            line,
            empty: is_empty_value(&body[eq + 1..]),
        });
    }
    out
}

/// A value that sets nothing: `KEY=`, `KEY=""`, `KEY=''` or `KEY=   `.
fn is_empty_value(value: &str) -> bool {
    let value = value.trim();
    value.is_empty() || value == "\"\"" || value == "''"
}

fn is_valid_name(name: &str) -> bool {
    name.chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '-')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    #[test]
    fn parses_plain_pairs() {
        let entries = parse("API_URL=http://localhost:3000\nSTRIPE_KEY=sk_test\n");
        assert_eq!(
            entries,
            vec![
                Entry {
                    name: "API_URL".into(),
                    line: 1,
                    empty: false
                },
                Entry {
                    name: "STRIPE_KEY".into(),
                    line: 2,
                    empty: false
                },
            ]
        );
    }

    #[test]
    fn skips_comments_blanks_and_commented_out_keys() {
        let text = "# a comment\n\n# OLD_KEY=1\nAPI_URL=\n";
        let entries = parse(text);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "API_URL");
        assert_eq!(entries[0].line, 4);
    }

    #[test]
    fn marks_a_key_declared_with_an_empty_value() {
        let entries = parse("EMPTY=\nQUOTED_EMPTY=\"\"\nSINGLE=''\nSPACED=   \nFILLED=1\n");
        let mut empties = Vec::new();
        let mut filled = Vec::new();
        for entry in &entries {
            if entry.empty {
                empties.push(entry.name.as_str());
            } else {
                filled.push(entry.name.as_str());
            }
        }
        assert_eq!(empties, vec!["EMPTY", "QUOTED_EMPTY", "SINGLE", "SPACED"]);
        assert_eq!(filled, vec!["FILLED"]);
    }

    #[test]
    fn handles_export_prefix_and_quoted_values_with_equals() {
        let text = "export DATABASE_URL=\"postgres://u:p@h/db?a=1\"\nJWT_SECRET='abc=def'\n";
        let entries = parse(text);
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].name, "DATABASE_URL");
        assert_eq!(entries[1].name, "JWT_SECRET");
    }

    #[test]
    fn keeps_first_occurrence_and_reports_its_line() {
        let entries = parse("A=1\nB=2\nA=3\n");
        assert_eq!(entries.len(), 2);
        assert_eq!(
            entries[0],
            Entry {
                name: "A".into(),
                line: 1,
                empty: false
            }
        );
    }

    #[test]
    fn ignores_lines_without_a_key() {
        let entries = parse("=novalue\nnot a pair\n  \nOK=1\n");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "OK");
    }

    #[test]
    fn detects_the_only_candidate() {
        let dir = TempDir::new("env-one");
        dir.write(".env.sample", "A=1\n");
        let choice = detect(&dir.path).expect("should detect .env.sample");
        assert_eq!(choice.name, ".env.sample");
        assert!(choice.others.is_empty());
    }

    #[test]
    fn prefers_env_example_when_several_exist() {
        let dir = TempDir::new("env-many");
        dir.write(".env.sample", "A=1\n");
        dir.write(".env.example", "A=1\n");
        dir.write(".env.dist", "A=1\n");
        let choice = detect(&dir.path).expect("should detect");
        assert_eq!(choice.name, ".env.example");
        assert_eq!(choice.others, vec![".env.sample".to_string(), ".env.dist".to_string()]);
    }

    #[test]
    fn candidate_order_decides_between_two_equally_plausible_files() {
        let dir = TempDir::new("env-order");
        dir.write(".env.development.example", "A=1\n");
        dir.write(".env.template", "A=1\n");
        let choice = detect(&dir.path).unwrap();
        assert_eq!(choice.name, ".env.template");
        assert_eq!(choice.others, vec![".env.development.example".to_string()]);
    }

    #[test]
    fn returns_none_when_nothing_matches() {
        let dir = TempDir::new("env-none");
        dir.write("package.json", "{}");
        assert!(detect(&dir.path).is_none());
    }
}
