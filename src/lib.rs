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
    pub env_file: Option<PathBuf>,
    pub config_path: Option<PathBuf>,
    pub extra_ignores: Vec<String>,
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

    let (env_path, env_source, others) = resolve_env_file(&root, opts, &cfg)?;

    let entries = envfile::parse(&std::fs::read_to_string(&env_path).map_err(|e| {
        format!("cannot read env file `{}`: {e}", env_path.display())
    })?);

    let scan = scan::scan_tree(&root, &ignores);

    Ok(report::build(
        &root,
        &env_path,
        env_source,
        others,
        &entries,
        &scan,
    ))
}

fn resolve_env_file(
    root: &Path,
    opts: &Options,
    cfg: &config::Config,
) -> Result<(PathBuf, &'static str, Vec<String>), String> {
    if let Some(p) = &opts.env_file {
        let path = if p.is_absolute() || p.exists() { p.clone() } else { root.join(p) };
        if !path.is_file() {
            return Err(format!("env file `{}` not found", path.display()));
        }
        let mut others = Vec::new();
        if let Some(choice) = envfile::detect(root) {
            others.push(choice.name);
            for other in choice.others {
                others.push(other);
            }
        }
        return Ok((path, "flag", others));
    }

    if let Some(name) = &cfg.env_file {
        let path = root.join(name);
        if !path.is_file() {
            return Err(format!(
                "env file `{name}` from envdoctor.config.json not found under `{}`",
                root.display()
            ));
        }
        return Ok((path, "config", Vec::new()));
    }

    match envfile::detect(root) {
        Some(choice) => Ok((choice.path, "auto", choice.others)),
        None => Err(format!(
            "no env example file found under `{}` (looked for {}). Pass --env-file <path> to point at yours.",
            root.display(),
            envfile::CANDIDATES.join(", ")
        )),
    }
}
