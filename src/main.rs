//! Loadline keeps the documents that AI coding agents rely on small, linked
//! and current.

mod check;
mod citations;
mod config;
mod context;
mod entry;
mod findings;
mod frontmatter;
mod imports;
mod json;
mod layout;
mod links;
mod markdown;
mod measure;
mod patterns;
mod records;
mod references;
mod repeats;
mod repo;
mod show;
mod status;
mod text;
mod tokens;

use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

use config::{Config, ConfigError};
use context::Question;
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
    /// Print every open and active record that applies to files or folders: decisions, bugs, edge
    /// cases and any other type. Run it before you change them
    #[command(
        after_help = CONTEXT_EXIT_CODES,
        after_long_help = CONTEXT_HELP,
        override_usage = "loadline context [OPTIONS] <PATH>...\n       \
                          loadline context [OPTIONS] --changed [PATH]..."
    )]
    Context {
        /// Files or folders, which need not exist yet. A folder stands for everything in it
        #[arg(value_name = "PATH", required_unless_present = "changed")]
        paths: Vec<PathBuf>,
        /// Add the files changed since this branch left the default branch, committed or not
        #[arg(long)]
        changed: bool,
        /// Include retired records, such as fixed bugs and superseded decisions
        #[arg(long)]
        all: bool,
        /// The most tokens to print, counted as 4 characters each, and at least 500
        #[arg(long, value_name = "TOKENS", default_value_t = context::DEFAULT_LIMIT)]
        #[arg(value_parser = parse_limit)]
        limit: usize,
        /// Print one JSON object within the same limit, even if the command fails
        #[arg(long)]
        json: bool,
    },
    /// Print records whole, given their IDs, with what replaced them
    #[command(after_help = SHOW_EXIT_CODES)]
    Show {
        /// IDs, such as D-012. Each record is printed once, in this order
        #[arg(value_name = "ID", required = true)]
        ids: Vec<String>,
        /// Print one JSON object, even if the command fails
        #[arg(long)]
        json: bool,
    },
    /// Print the state of the repository on one screen: open records, how many there are of each
    /// type and status, and the files nearest to their limits or over them
    #[command(after_help = STATUS_EXIT_CODES)]
    Status {
        /// Print one JSON object with everything, even if the command fails
        #[arg(long)]
        json: bool,
    },
}

const CONTEXT_EXIT_CODES: &str = "Exit codes: 0 whether or not a record applies, 2 wrong usage, a \
                                  mistake in loadline.toml, or a failure such as no Git \
                                  repository.";

const SHOW_EXIT_CODES: &str = "Exit codes: 0 fine, 1 at least one ID has no record that can be \
                               printed, 2 wrong usage, a mistake in loadline.toml, or a failure \
                               such as no Git repository.";

const STATUS_EXIT_CODES: &str = "Exit codes: 0 whatever it finds, because `loadline check` is what \
                                 fails, 2 wrong usage, a mistake in loadline.toml, or a failure \
                                 such as no Git repository.";

/// What `context --help` says after the options.
const CONTEXT_HELP: &str = "\
Examples:
  loadline context src/auth/login.rs
  loadline context src/auth docs/api.md --limit 8000
  loadline context --changed

A record applies if a file cites its ID, as in `// See D-012`, or if a pattern in its `paths`
matches. A citation of a superseded record leads to the one that replaced it.

Open records come first, then those that a file cites, those with the most specific pattern, and the
newest. Each is printed whole if it fits in the limit. Its own text is indented, and all other lines
are Loadline's. The rest are listed with their files, and whatever is cut from a list is counted.

Exit codes: 0 whether or not a record applies, 2 wrong usage, a mistake in loadline.toml, or a
failure such as no Git repository.";

fn parse_limit(text: &str) -> Result<usize, String> {
    let limit = text.parse().ok();
    limit
        .filter(|&limit| limit >= context::LOWEST_LIMIT)
        .ok_or_else(|| {
            format!(
                "write a whole number of tokens, such as {}, and at least {}",
                context::DEFAULT_LIMIT,
                context::LOWEST_LIMIT
            )
        })
}

/// Why a command could not do its work.
struct Failure {
    message: String,
    /// The file that has the mistake, if it is in one, and the line.
    path: Option<&'static str>,
    line: Option<usize>,
}

/// What a command prints, and its exit code.
type Outcome = Result<(String, u8), Failure>;

fn main() -> ExitCode {
    let (json, outcome) = match Cli::parse().command {
        Command::Check { json, strict } => (json, check(strict, json)),
        Command::Context {
            paths,
            changed,
            all,
            limit,
            json,
        } => {
            let question = Question {
                paths,
                changed,
                all,
            };
            (json, find_context(&question, limit, json))
        }
        Command::Show { ids, json } => (json, show(&ids, json)),
        Command::Status { json } => (json, show_status(json)),
    };
    let (output, code) = match outcome {
        Ok((output, code)) => (Some(output), code),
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

/// What every command starts from.
struct Workspace {
    repo: Repo,
    config: Config,
    records: Records,
}

impl Workspace {
    /// Reads the repository of the current folder.
    fn open() -> Result<Self, Failure> {
        let repo = Repo::discover()?;
        let config = Config::load(&repo)?;
        let records = Records::load(&repo, &config);
        Ok(Self {
            repo,
            config,
            records,
        })
    }
}

/// Writes only the form that was asked for.
fn write_as(
    json: bool,
    to_json: impl FnOnce() -> Value,
    to_text: impl FnOnce() -> String,
) -> String {
    if json {
        to_json().to_string()
    } else {
        to_text()
    }
}

fn check(strict: bool, json: bool) -> Outcome {
    let own = Workspace::open()?;
    let report = check::run(&own.repo, &own.config, &own.records, strict);
    let output = write_as(json, || report.to_json(), || report.to_string());
    Ok((output, if report.passed() { 0 } else { PROBLEMS_FOUND }))
}

fn find_context(question: &Question, limit: usize, json: bool) -> Outcome {
    let own = Workspace::open()?;
    let context = context::find(&own.repo, &own.records, question).map_err(Failure::new)?;
    let output = write_as(json, || context.to_json(limit), || context.to_text(limit));
    Ok((output, 0))
}

fn show(ids: &[String], json: bool) -> Outcome {
    let own = Workspace::open()?;
    let shown = show::find(&own.repo, &own.config, &own.records, ids);
    let output = write_as(json, || shown.to_json(), || shown.to_text());
    let code = if shown.is_complete() {
        0
    } else {
        PROBLEMS_FOUND
    };
    Ok((output, code))
}

fn show_status(json: bool) -> Outcome {
    let own = Workspace::open()?;
    let status = status::find(&own.repo, &own.config, &own.records);
    let output = write_as(json, || status.to_json(), || status.to_text());
    Ok((output, 0))
}

impl Failure {
    fn new(message: String) -> Self {
        Self {
            message,
            path: None,
            line: None,
        }
    }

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
        Self::new(error.to_string())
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
