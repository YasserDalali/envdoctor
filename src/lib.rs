//! envdoctor: find environment variables used in code but missing from the env
//! example file, and variables defined there that nothing uses.

pub mod config;
pub mod envfile;
pub mod report;
pub mod scan;

#[cfg(test)]
pub mod testutil;

use std::path::{Path, PathBuf};

use report::Report;

/// Exit code when the scan is clean.
pub const EXIT_OK: u8 = 0;
/// Exit code when MISSING is non-empty (the CI gate).
pub const EXIT_MISSING: u8 = 1;
/// Exit code for usage and input errors.
pub const EXIT_ERROR: u8 = 2;

/// Everything the CLI can ask for. Every field is optional so the config file
/// can fill the gaps; the CLI wins where both are set.
#[derive(Debug, Default)]
pub struct Options {
    pub root: Option<PathBuf>,
    pub env_file: Vec<PathBuf>,
    pub config_path: Option<PathBuf>,
    pub extra_ignores: Vec<String>,
    /// Treat a file that could not be read or parsed as a failure.
    pub strict: bool,
    /// What a key declared with an empty value does. `None` takes the config
    /// file's answer, and `fail` when the config is silent.
    pub empty: Option<config::EmptySeverity>,
}

/// Resolve the settings, scan the tree and build the report.
pub fn analyze(opts: &Options) -> Result<Report, String> {
    let cfg = match &opts.config_path {
        Some(path) => config::load(path)?,
        None => None,
    };
    let cfg = cfg.unwrap_or_default();

    let root = match (&opts.root, &cfg.root) {
        (Some(path), _) => path.clone(),
        (None, Some(text)) => PathBuf::from(text),
        (None, None) => PathBuf::from("."),
    };

    if !root.is_dir() {
        return Err(format!("`{}` is not a directory", root.display()));
    }

    let mut ignores = cfg.ignore.clone();
    for pattern in &opts.extra_ignores {
        ignores.push(pattern.clone());
    }

    let (env_paths, env_source, others) = resolve_env_files(&root, opts, &cfg)?;

    let mut env_files = Vec::new();
    for path in &env_paths {
        let text = std::fs::read_to_string(path).map_err(|e| {
            format!("cannot read env file `{}`: {e}", path.display())
        })?;
        env_files.push(envfile::File {
            name: scan::relative_display(&root, path),
            entries: envfile::parse(&text),
        });
    }

    let scan = scan::scan_tree(&root, &ignores);

    let empty = opts.empty.or(cfg.empty).unwrap_or_default();

    Ok(report::build(
        &root,
        &env_files,
        env_source,
        others,
        &scan,
        opts.strict,
        empty,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    fn options(root: &Path, env_files: &[&str]) -> Options {
        Options {
            root: Some(root.to_path_buf()),
            env_file: env_files.iter().map(PathBuf::from).collect(),
            ..Options::default()
        }
    }

    #[test]
    fn reads_several_env_files_in_one_run() {
        let dir = TempDir::new("multi-env");
        dir.write("apps/web/.env.example", "WEB_ONLY=1\n");
        dir.write("apps/api/.env.example", "API_ONLY=1\n");
        dir.write(
            "apps/web/src/app.ts",
            "process.env.WEB_ONLY;\nprocess.env.API_ONLY;\n",
        );

        let report = analyze(&options(
            &dir.path,
            &["apps/web/.env.example", "apps/api/.env.example"],
        ))
        .unwrap();

        assert_eq!(
            report.env_files,
            vec![
                "apps/web/.env.example".to_string(),
                "apps/api/.env.example".to_string()
            ]
        );
        assert!(report.missing.is_empty(), "{:?}", report.missing);
        assert!(report.unused.is_empty(), "{:?}", report.unused);
    }

    #[test]
    fn names_each_declaration_against_the_file_that_declares_it() {
        let dir = TempDir::new("multi-env-unused");
        dir.write("apps/web/.env.example", "WEB_ONLY=1\n");
        dir.write("apps/api/.env.example", "\nAPI_ONLY=1\n");
        dir.write("apps/web/src/app.ts", "process.env.WEB_ONLY;\n");

        let report = analyze(&options(
            &dir.path,
            &["apps/web/.env.example", "apps/api/.env.example"],
        ))
        .unwrap();

        assert!(report.missing.is_empty(), "{:?}", report.missing);
        assert_eq!(report.unused.len(), 1, "{:?}", report.unused);
        assert_eq!(report.unused[0].name, "API_ONLY");
        assert_eq!(report.unused[0].file, "apps/api/.env.example");
        assert_eq!(report.unused[0].line, 2);
    }

    #[test]
    fn strict_turns_an_unparsed_file_into_a_failure() {
        let dir = TempDir::new("strict");
        dir.write(".env.example", "USED=1\n");
        dir.write("src/app.ts", "process.env.USED;\n");
        dir.write("src/broken.ts", "export const = ;\n");

        let lenient = analyze(&Options {
            root: Some(dir.path.clone()),
            ..Options::default()
        })
        .unwrap();
        assert!(!lenient.warnings.is_empty(), "the broken file should warn");
        assert!(lenient.missing.is_empty());
        assert_eq!(lenient.exit_code(), 0, "a warning alone is not a failure");

        let strict = analyze(&Options {
            root: Some(dir.path.clone()),
            strict: true,
            ..Options::default()
        })
        .unwrap();
        assert!(strict.strict);
        assert_eq!(strict.exit_code(), 1, "strict fails on a scan it could not finish");
    }

    #[test]
    fn empty_keys_fail_by_default_and_warn_when_the_config_says_so() {
        use crate::config::EmptySeverity;

        let dir = TempDir::new("empty-severity");
        dir.write(".env.example", "STRIPE_SECRET_KEY=\nUSED=1\n");
        dir.write(
            "src/app.ts",
            "process.env.STRIPE_SECRET_KEY;\nprocess.env.USED;\n",
        );

        let default = analyze(&Options {
            root: Some(dir.path.clone()),
            ..Options::default()
        })
        .unwrap();
        assert_eq!(default.empty.len(), 1, "{:?}", default.empty);
        assert_eq!(default.empty_severity, EmptySeverity::Fail);
        assert_eq!(default.exit_code(), 1, "a blank key fails the run by default");

        dir.write("envdoctor.config.json", r#"{ "emptyKeys": "warn" }"#);
        let configured = analyze(&Options {
            root: Some(dir.path.clone()),
            config_path: Some(dir.path.join("envdoctor.config.json")),
            ..Options::default()
        })
        .unwrap();
        assert_eq!(configured.empty.len(), 1, "{:?}", configured.empty);
        assert_eq!(configured.empty_severity, EmptySeverity::Warn);
        assert_eq!(configured.exit_code(), 0, "the config turns it into a warning");
    }

    #[test]
    fn the_flag_overrides_the_config_file() {
        use crate::config::EmptySeverity;

        let dir = TempDir::new("empty-flag");
        dir.write(".env.example", "STRIPE_SECRET_KEY=\n");
        dir.write("src/app.ts", "process.env.STRIPE_SECRET_KEY;\n");
        dir.write("envdoctor.config.json", r#"{ "emptyKeys": "warn" }"#);

        let report = analyze(&Options {
            root: Some(dir.path.clone()),
            config_path: Some(dir.path.join("envdoctor.config.json")),
            empty: Some(EmptySeverity::Fail),
            ..Options::default()
        })
        .unwrap();
        assert_eq!(report.empty_severity, EmptySeverity::Fail);
        assert_eq!(report.exit_code(), 1, "--empty fail wins over the config");
    }

    #[test]
    fn a_missing_env_file_in_the_list_is_an_error() {
        let dir = TempDir::new("multi-env-missing");
        dir.write("apps/web/.env.example", "WEB_ONLY=1\n");
        let error = analyze(&options(
            &dir.path,
            &["apps/web/.env.example", "apps/api/.env.example"],
        ))
        .unwrap_err();
        assert!(error.contains("apps/api/.env.example"), "{error}");
    }
}

/// Every env example file this run compares against: the `--env-file` flags,
/// the config file's list, or auto-detection.
fn resolve_env_files(
    root: &Path,
    opts: &Options,
    cfg: &config::Config,
) -> Result<(Vec<PathBuf>, &'static str, Vec<String>), String> {
    if !opts.env_file.is_empty() {
        let mut paths = Vec::new();
        for given in &opts.env_file {
            let path = if given.is_absolute() || given.exists() {
                given.clone()
            } else {
                root.join(given)
            };
            if !path.is_file() {
                return Err(format!("env file `{}` not found", path.display()));
            }
            paths.push(path);
        }
        let mut others = Vec::new();
        if let Some(choice) = envfile::detect(root) {
            others.push(choice.name);
            for other in choice.others {
                others.push(other);
            }
        }
        return Ok((paths, "flag", others));
    }

    if !cfg.env_file.is_empty() {
        let mut paths = Vec::new();
        for name in &cfg.env_file {
            let path = root.join(name);
            if !path.is_file() {
                return Err(format!(
                    "env file `{name}` from envdoctor.config.json not found under `{}`",
                    root.display()
                ));
            }
            paths.push(path);
        }
        return Ok((paths, "config", Vec::new()));
    }

    match envfile::detect(root) {
        Some(choice) => Ok((vec![choice.path], "auto", choice.others)),
        None => Err(format!(
            "no env example file found under `{}` (looked for {}). Pass --env-file <path> to point at yours.",
            root.display(),
            envfile::CANDIDATES.join(", ")
        )),
    }
}
