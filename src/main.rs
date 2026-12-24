//! Loadline keeps the documents that AI coding agents rely on small, linked
//! and current.

mod check;
mod citations;
mod config;
mod entry;
mod findings;
mod frontmatter;
mod imports;
mod json;
mod links;
mod markdown;
mod patterns;
mod records;
mod references;
mod repeats;
mod repo;
mod text;
mod tokens;

use std::io::{self, Write};
use std::process::ExitCode;

use clap::{Parser, Subcommand};

use config::{Config, ConfigError};
use json::Value;
use records::Records;
use repo::{DiscoverError, Repo};

const PROBLEMS_FOUND: u8 = 1;
const INTERNAL_FAILURE: u8 = 2;

const EXIT_CODES: &str = "Exit codes: 0 fine, 1 problems found, or warnings with --strict, 2 wrong \
                          usage, a mistake in loadline.toml, or a failure such as no Git \
                          repository.";

/// Keeps the documents that AI coding agents rely on small, linked and current.
#[derive(Parser)]
#[command(version, after_help = EXIT_CODES)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Check the size of every AGENTS.md, CLAUDE.md and other file that agents always load, and
    /// of the files that have a limit in loadline.toml. With a [records] table in it, also check
    /// every record
    #[command(after_help = EXIT_CODES)]
    Check {
        /// Print one JSON object with every finding and file, even if the check cannot run
        #[arg(long)]
        json: bool,
        /// Fail with exit code 1 on warnings too, such as an import of a missing file
        #[arg(long)]
        strict: bool,
    },
    /// List the files changed on this branch
    #[command(hide = true)]
    Context {
        /// Use the files changed since this branch left the default branch
        #[arg(long, required = true)]
        changed: bool,
    },
}

/// Why a command could not do its work.
struct Failure {
    message: String,
    /// The file that has the mistake, if it is in one, and the line.
    path: Option<&'static str>,
    line: Option<usize>,
}

fn main() -> ExitCode {
    let (json, result) = match Cli::parse().command {
        Command::Check { json, strict } => (json, check(strict)),
        Command::Context { .. } => return context_of_changes(),
    };
    let (output, code) = match result {
        Ok(report) => {
            let output = if json {
                report.to_json().to_string()
            } else {
                report.to_string()
            };
            let code = if report.passed() { 0 } else { PROBLEMS_FOUND };
            (Some(output), code)
        }
        Err(failure) => {
            print_error(&failure.message);
            let output = json.then(|| failure.to_json().to_string());
            (output, INTERNAL_FAILURE)
        }
    };
    match output.map_or(Ok(()), |output| print(&output)) {
        Ok(()) => ExitCode::from(code),
        Err(message) => {
            print_error(&message);
            ExitCode::from(INTERNAL_FAILURE)
        }
    }
}

fn check(strict: bool) -> Result<check::Report, Failure> {
    let repo = Repo::discover()?;
    let config = Config::load(&repo)?;
    let records = Records::load(&repo, &config);
    Ok(check::run(&repo, &config, &records, strict))
}

/// Prints what the changed files were compared with, one path on each line, then
/// what could not be compared.
fn context_of_changes() -> ExitCode {
    let changed = match Repo::discover().and_then(|repo| repo.changed()) {
        Ok(changed) => changed,
        Err(error) => {
            print_error(&error.to_string());
            return ExitCode::from(INTERNAL_FAILURE);
        }
    };
    let mut output = vec![format!("compared with {}", changed.compared_with)];
    output.extend(changed.paths.iter().map(ToString::to_string));
    output.extend(changed.gaps.iter().map(|gap| format!("note: {gap}")));
    match print(&output.join("\n")) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            print_error(&message);
            ExitCode::from(INTERNAL_FAILURE)
        }
    }
}

impl Failure {
    /// The error has the fields of a finding that apply to it. The findings are
    /// left out rather than empty, because nobody looked.
    fn to_json(&self) -> Value {
        let mut fields = vec![("message", self.message.as_str().into())];
        fields.extend(self.path.map(|path| ("path", path.into())));
        fields.extend(self.line.map(|line| ("line", Value::Number(line))));
        json::document("error", vec![("error", Value::Object(fields))])
    }
}

impl From<DiscoverError> for Failure {
    fn from(error: DiscoverError) -> Self {
        Self {
            message: error.to_string(),
            path: None,
            line: None,
        }
    }
}

impl From<ConfigError> for Failure {
    fn from(error: ConfigError) -> Self {
        Self {
            message: error.to_string(),
            path: Some(config::FILE),
            line: error.line(),
        }
    }
}

fn print_error(message: &str) {
    // Nothing useful can be done if stderr is closed too.
    let _ = writeln!(io::stderr(), "error: {message}");
}

/// Writes to stdout. Unlike `println!`, it does not panic if the reader has
/// gone away, as in `loadline check | head -0`.
fn print(output: &str) -> Result<(), String> {
    let mut stdout = io::stdout().lock();
    match writeln!(stdout, "{output}").and_then(|()| stdout.flush()) {
        Err(error) if error.kind() != io::ErrorKind::BrokenPipe => Err(format!(
            "could not write the report: {error}. Check where the output is being sent."
        )),
        _ => Ok(()),
    }
}
