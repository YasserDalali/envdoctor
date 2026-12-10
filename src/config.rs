//! Optional `envdoctor.config.json`.

use std::path::Path;

use serde::Deserialize;

#[derive(Debug, Default, Clone, Deserialize, PartialEq, Eq)]
pub struct Config {
    /// Path to the env example file, relative to the scan root.
    #[serde(default, rename = "envFile", alias = "env_file")]
    pub env_file: Option<String>,
    /// Directory to scan.
    #[serde(default)]
    pub root: Option<String>,
    /// Extra gitignore-style patterns to skip, on top of the built-in list.
    #[serde(default)]
    pub ignore: Vec<String>,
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
        assert_eq!(cfg.env_file.as_deref(), Some(".env.sample"));
        assert_eq!(cfg.root.as_deref(), Some("app"));
        assert_eq!(cfg.ignore, vec!["fixtures/**".to_string()]);
    }

    #[test]
    fn accepts_snake_case_env_file() {
        let dir = TempDir::new("cfg-snake");
        dir.write("envdoctor.config.json", r#"{ "env_file": ".env.dist" }"#);
        let cfg = load(&dir.path.join("envdoctor.config.json")).unwrap().unwrap();
        assert_eq!(cfg.env_file.as_deref(), Some(".env.dist"));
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
