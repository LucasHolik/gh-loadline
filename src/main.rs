//! Loadline keeps the documents that AI coding agents rely on small, linked
//! and current.

mod check;
mod config;
mod entry;
mod imports;
mod repo;
mod text;
mod tokens;

use std::io::{self, Write};
use std::process::ExitCode;

use clap::{Parser, Subcommand};

use config::Config;
use repo::Repo;

const PROBLEMS_FOUND: u8 = 1;
const INTERNAL_FAILURE: u8 = 2;

/// Keeps the documents that AI coding agents rely on small, linked and current.
#[derive(Parser)]
#[command(
    version,
    after_help = "Exit codes: 0 fine, 1 problems found, 2 wrong usage, a mistake in \
                  loadline.toml, or a failure such as no Git repository."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Check the size of every AGENTS.md, CLAUDE.md and other file that agents always load, and
    /// of the files that have a limit in loadline.toml
    Check,
}

fn main() -> ExitCode {
    let result = match Cli::parse().command {
        Command::Check => check(),
    };
    result.unwrap_or_else(|message| {
        // Nothing useful can be done if stderr is closed too.
        let _ = writeln!(io::stderr(), "error: {message}");
        ExitCode::from(INTERNAL_FAILURE)
    })
}

fn check() -> Result<ExitCode, String> {
    let repo = Repo::discover().map_err(|error| error.to_string())?;
    let config = Config::load(&repo).map_err(|error| error.to_string())?;
    let report = check::run(&repo, &config);
    print(&report.to_string())?;
    Ok(if report.passed() {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(PROBLEMS_FOUND)
    })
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
