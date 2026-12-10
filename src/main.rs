use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, ValueEnum};
use envdoctor::config::EmptySeverity;
use envdoctor::{analyze, Options, EXIT_ERROR, EXIT_OK};

/// What a key declared with an empty value does to the run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum EmptyMode {
    /// Fail the run, the same as a missing key. The default.
    Fail,
    /// List the key and warn, and let the run pass.
    Warn,
}

impl From<EmptyMode> for EmptySeverity {
    fn from(mode: EmptyMode) -> Self {
        match mode {
            EmptyMode::Fail => EmptySeverity::Fail,
            EmptyMode::Warn => EmptySeverity::Warn,
        }
    }
}

/// Find environment variables used in your code but missing from the env
/// example file, and variables defined there that nothing uses.
#[derive(Debug, Parser)]
#[command(name = "envdoctor", version, about, long_about = None)]
struct Cli {
    /// Directory to scan.
    #[arg(default_value = ".")]
    path: PathBuf,

    /// Env example file to compare against, instead of auto-detection. Repeat
    /// the flag to compare against several files at once.
    #[arg(short = 'e', long = "env-file")]
    env_file: Vec<PathBuf>,

    /// Config file to read.
    #[arg(long = "config", default_value = "envdoctor.config.json")]
    config: PathBuf,

    /// Ignore the config file even if it exists.
    #[arg(long = "no-config")]
    no_config: bool,

    /// Print the report as JSON.
    #[arg(long)]
    json: bool,

    /// Fail when a file cannot be read or parsed, so CI cannot pass on a scan
    /// that may be incomplete.
    #[arg(long)]
    strict: bool,

    /// What a key declared with an empty value does: `fail` the run (default)
    /// or only `warn`. Overrides emptyKeys in the config file.
    #[arg(long, value_enum, value_name = "fail|warn")]
    empty: Option<EmptyMode>,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    run(&cli)
}

fn run(cli: &Cli) -> ExitCode {
    let report = match analyze(&options_from(cli)) {
        Ok(report) => report,
        Err(message) => {
            eprintln!("envdoctor: {message}");
            return ExitCode::from(EXIT_ERROR);
        }
    };

    let text = if cli.json {
        report.to_json()
    } else {
        report.render()
    };

    if !print_report(&text) {
        return ExitCode::from(EXIT_OK);
    }
    ExitCode::from(report.exit_code())
}

fn options_from(cli: &Cli) -> Options {
    let config_path = if cli.no_config {
        None
    } else {
        Some(cli.config.clone())
    };

    Options {
        root: Some(cli.path.clone()),
        env_file: cli.env_file.clone(),
        config_path,
        extra_ignores: Vec::new(),
        strict: cli.strict,
        empty: cli.empty.map(EmptySeverity::from),
    }
}

/// Write the report to stdout. Returns false when the reader closed the pipe
/// early, as `envdoctor | head` does, which is not an error.
fn print_report(text: &str) -> bool {
    let mut text = text.to_string();
    if !text.ends_with('\n') {
        text.push('\n');
    }

    let mut stdout = std::io::stdout().lock();
    let written = write!(stdout, "{text}");
    written.and_then(|_| stdout.flush()).is_ok()
}
