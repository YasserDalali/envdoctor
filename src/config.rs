//! Optional `envdoctor.config.json`.

use std::path::Path;

use serde::{Deserialize, Deserializer, Serialize};

/// What a key declared with an empty value does to the run.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EmptySeverity {
    /// A blank key fails the run, the same as a missing one. The default.
    #[default]
    Fail,
    /// A blank key is listed and warned about, and the run still passes.
    Warn,
}

impl EmptySeverity {
    pub fn as_str(self) -> &'static str {
        match self {
            EmptySeverity::Fail => "fail",
            EmptySeverity::Warn => "warn",
        }
    }
}

#[derive(Debug, Default, Clone, Deserialize, PartialEq, Eq)]
pub struct Config {
    /// Paths to the env example files, relative to the scan root. One string or
    /// a list of them, so a repo with one example per package fits in one file.
    #[serde(
        default,
        rename = "envFile",
        alias = "env_file",
        deserialize_with = "one_or_many"
    )]
    pub env_file: Vec<String>,
    /// Directory to scan.
    #[serde(default)]
    pub root: Option<String>,
    /// Extra gitignore-style patterns to skip, on top of the built-in list.
    #[serde(default)]
    pub ignore: Vec<String>,
    /// What a key declared with an empty value does: `"fail"` (the default)
    /// or `"warn"`.
    #[serde(default, rename = "emptyKeys", alias = "empty_keys", alias = "empty")]
    pub empty: Option<EmptySeverity>,
}

/// Accept `"envFile": "a"` and `"envFile": ["a", "b"]`.
fn one_or_many<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMany {
        One(String),
        Many(Vec<String>),
    }

    Ok(match OneOrMany::deserialize(deserializer)? {
        OneOrMany::One(name) => vec![name],
        OneOrMany::Many(names) => names,
    })
}

/// Load the config file. A missing file is not an error; a malformed one is.
pub fn load(path: &Path) -> Result<Option<Config>, String> {
    if !path.exists() {
        return Ok(None);
    }
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read `{}`: {e}", path.display()))?;
    let cfg: Config = serde_json::from_str(&text)
        .map_err(|e| format!("invalid JSON in `{}`: {e}", path.display()))?;
    Ok(Some(cfg))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    #[test]
    fn reads_env_file_root_and_ignore() {
        let dir = TempDir::new("cfg-ok");
        dir.write(
            "envdoctor.config.json",
            r#"{ "envFile": ".env.sample", "root": "app", "ignore": ["fixtures/**"] }"#,
        );
        let cfg = load(&dir.path.join("envdoctor.config.json")).unwrap().unwrap();
        assert_eq!(cfg.env_file, vec![".env.sample".to_string()]);
        assert_eq!(cfg.root.as_deref(), Some("app"));
        assert_eq!(cfg.ignore, vec!["fixtures/**".to_string()]);
    }

    #[test]
    fn accepts_snake_case_env_file() {
        let dir = TempDir::new("cfg-snake");
        dir.write("envdoctor.config.json", r#"{ "env_file": ".env.dist" }"#);
        let cfg = load(&dir.path.join("envdoctor.config.json")).unwrap().unwrap();
        assert_eq!(cfg.env_file, vec![".env.dist".to_string()]);
    }

    #[test]
    fn accepts_a_list_of_env_files() {
        let dir = TempDir::new("cfg-env-list");
        dir.write(
            "envdoctor.config.json",
            r#"{ "envFile": ["apps/web/.env.example", "apps/api/.env.example"] }"#,
        );
        let cfg = load(&dir.path.join("envdoctor.config.json")).unwrap().unwrap();
        assert_eq!(
            cfg.env_file,
            vec![
                "apps/web/.env.example".to_string(),
                "apps/api/.env.example".to_string()
            ]
        );
    }

    #[test]
    fn empty_keys_fail_the_run_unless_the_config_says_otherwise() {
        let dir = TempDir::new("cfg-empty-default");
        dir.write("envdoctor.config.json", r#"{ "envFile": ".env.sample" }"#);
        let cfg = load(&dir.path.join("envdoctor.config.json")).unwrap().unwrap();
        assert_eq!(cfg.empty, None);
        assert_eq!(cfg.empty.unwrap_or_default(), EmptySeverity::Fail);
    }

    #[test]
    fn reads_empty_keys_as_warn() {
        for text in [
            r#"{ "emptyKeys": "warn" }"#,
            r#"{ "empty_keys": "warn" }"#,
            r#"{ "empty": "warn" }"#,
        ] {
            let dir = TempDir::new("cfg-empty-warn");
            dir.write("envdoctor.config.json", text);
            let cfg = load(&dir.path.join("envdoctor.config.json")).unwrap().unwrap();
            assert_eq!(cfg.empty, Some(EmptySeverity::Warn), "{text}");
        }
    }

    #[test]
    fn reads_empty_keys_as_fail() {
        let dir = TempDir::new("cfg-empty-fail");
        dir.write("envdoctor.config.json", r#"{ "emptyKeys": "fail" }"#);
        let cfg = load(&dir.path.join("envdoctor.config.json")).unwrap().unwrap();
        assert_eq!(cfg.empty, Some(EmptySeverity::Fail));
    }

    #[test]
    fn an_unknown_empty_keys_value_is_an_error() {
        let dir = TempDir::new("cfg-empty-bad");
        dir.write("envdoctor.config.json", r#"{ "emptyKeys": "maybe" }"#);
        let error = load(&dir.path.join("envdoctor.config.json")).unwrap_err();
        assert!(error.contains("unknown variant"), "{error}");
        assert!(error.contains("fail"), "{error}");
    }

    #[test]
    fn missing_config_is_not_an_error() {
        let dir = TempDir::new("cfg-missing");
        assert_eq!(load(&dir.path.join("envdoctor.config.json")).unwrap(), None);
    }

    #[test]
    fn malformed_config_is_an_error() {
        let dir = TempDir::new("cfg-bad");
        dir.write("envdoctor.config.json", "{ nope");
        assert!(load(&dir.path.join("envdoctor.config.json")).is_err());
    }
}
