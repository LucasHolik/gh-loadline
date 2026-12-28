//! Loadline keeps the documents that AI coding agents rely on small, linked
//! and current.

mod baseline;
mod block;
mod check;
mod citations;
mod config;
mod conflicts;
mod context;
mod entry;
mod findings;
mod frontmatter;
mod hook;
mod imports;
mod init;
mod json;
mod layout;
mod links;
mod logs;
mod markdown;
mod measure;
mod new;
mod next_id;
mod patterns;
mod records;
mod references;
mod renumber;
mod repeats;
mod repo;
mod show;
mod status;
mod text;
mod tokens;
mod writing;

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};

use config::{Config, ConfigError};
use context::Question;
use json::Value;
use new::Request;
use records::Records;
use repo::{DiscoverError, Repo};
use writing::Written;

const PROBLEMS_FOUND: u8 = 1;
const INTERNAL_FAILURE: u8 = 2;

const EXIT_CODES: &str = "Exit codes: 0 fine, 1 problems found, or warnings with --strict, 2 wrong \
                          usage, a mistake in loadline.toml or loadline-baseline.toml, or a \
                          failure such as no Git repository.";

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
    /// Set up Loadline in this repository, so that `loadline check` passes: loadline.toml, a block
    /// for agents in AGENTS.md, CLAUDE.md if there is none, and a list of the files that are too
    /// long already. Safe to run twice
    #[command(after_help = WRITING_EXIT_CODES, after_long_help = INIT_HELP)]
    Init {
        /// Say what would be written, and write nothing
        #[arg(long)]
        dry_run: bool,
        /// Also install a pre-commit hook that runs `loadline check` in this clone. If there is a
        /// hook or a hook manager already, print the lines to add instead
        #[arg(long)]
        hook: bool,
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
    /// Create a record with the next free ID, such as a decision or a bug, and print its path
    #[command(after_help = WRITING_EXIT_CODES, after_long_help = NEW_HELP)]
    New {
        /// decision, bug, edge-case, or a type that loadline.toml adds
        #[arg(value_name = "TYPE")]
        record_type: String,
        /// One line that says what it is about
        title: String,
        /// Files that it applies to: a path or pattern from the top of the repository, such as
        /// "src/auth/**". Repeat it for more
        #[arg(long = "path", value_name = "PATTERN")]
        paths: Vec<String>,
        /// The first open status of the type unless given, or with --supersedes the first active
        /// one
        #[arg(long)]
        status: Option<String>,
        /// A record that this one replaces, whose status becomes superseded, and whose paths this
        /// one takes over unless --path is given. Repeat it for more
        #[arg(long, value_name = "ID")]
        supersedes: Vec<String>,
    },
    /// Give a record another ID if two have the same one, and list what mentions the old ID
    #[command(after_help = WRITING_EXIT_CODES, after_long_help = RENUMBER_HELP)]
    Renumber {
        /// The record to change, which should be the newer of the two
        file: PathBuf,
    },
    /// Split a long Markdown log of decisions, bugs or edge cases into records. Shows what they would
    /// be, and writes them only with --write
    #[command(after_help = IMPORT_EXIT_CODES, after_long_help = IMPORT_HELP)]
    Import {
        /// The log, a Markdown file
        file: PathBuf,
        /// The status of every entry that has none in the log
        #[arg(long)]
        status: Option<String>,
        /// Write the records, all or none. The log stays as it is
        #[arg(long)]
        write: bool,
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
    /// Lower the sizes in loadline-baseline.toml to those that its files have now, and remove
    /// the entries that are no longer needed. It never raises or adds one
    #[command(after_help = WRITING_EXIT_CODES, after_long_help = BASELINE_HELP)]
    Baseline,
}

const WRITING_EXIT_CODES: &str = "Exit codes: 0 done, perhaps with warnings on stderr, 2 wrong \
                                  usage, a mistake in loadline.toml or loadline-baseline.toml, or \
                                  a failure.";

/// What `init --help` says after the options.
const INIT_HELP: &str = "\
It works on the whole repository, wherever you run it, and writes everything or nothing:

- loadline.toml, if there is none. It gets a [records] table if `loadline check` passes with it.
- One block in AGENTS.md that tells agents how to use Loadline. Only the text between its two marks
  is ever replaced.
- CLAUDE.md with the line `@AGENTS.md`, if Claude Code has no instructions here.
- loadline-baseline.toml, if there is none, with the size of each file that is over its limit
  already. Those may stay so, but not grow. If there is one, a run makes room in it only for what
  that run writes, and says so.

With --hook, it then installs a pre-commit hook, for this clone only. The hook checks the files on
disk, not what is staged, and lets a commit through where Loadline is not installed. Nothing is
installed where there is a hook, where core.hooksPath is set, or in a repository with files of a tool
such as Husky, pre-commit or Lefthook. The output then says what to add, and where.

Exit codes: 0 done, or there was nothing to do, perhaps with things left to correct, 2 wrong usage, a
mistake in loadline.toml or loadline-baseline.toml, or a failure, and then nothing was changed. If
only the hook could not be installed, the message says that the rest was done.";

/// What `new --help` says after the options.
const NEW_HELP: &str = "\
Examples:
  loadline new decision \"Keep sessions in cookies\" --path \"src/auth/**\"
  loadline new bug \"Login fails: no cookie\" --path src/auth/login.rs
  loadline new decision \"Keep sessions in a database\" --supersedes D-012

The ID is one above the highest that a record has, here or in any branch in this clone, or that a
Markdown file here mentions. Files in other branches count only by their names. Nothing is fetched,
staged or overwritten. Only the path of the new file goes to stdout. A _template.md in the folder of
the type replaces the text below the frontmatter.

Exit codes: 0 the record was written, perhaps with warnings on stderr, 2 wrong usage, a mistake in
loadline.toml or loadline-baseline.toml, or a failure.";

/// What `renumber --help` says after the options.
const RENUMBER_HELP: &str = "\
Example:
  loadline renumber docs/decisions/D-012-keep-sessions-in-cookies.md

Two branches can give the same ID to different records, which shows once they are merged. This
changes the `id` of the one named here and the ID in the name of its file. Whatever cites the old ID
may mean either record, so it is listed for review and not changed.

Exit codes: 0 the record was changed, perhaps with warnings on stderr, 2 wrong usage, a mistake in
loadline.toml or loadline-baseline.toml, or a failure.";

/// What `baseline --help` says after the options.
const BASELINE_HELP: &str = "\
loadline-baseline.toml lists files that were over their limits before Loadline came. They may stay
so, but `loadline check` fails if one of them grows. Up to 250 tokens of the frontmatter of a record
do not count as growth, so that `paths` can be added. Run this after you have shortened a file, and
commit the result. Raising a number means editing the baseline by hand, and is for a person to agree
to.

A file whose size is not known now keeps its entry, for example if it cannot be read or a sparse
checkout left it out.

Exit codes: 0 done, or there was nothing to do, perhaps with notes on stderr, 2 wrong usage, a
mistake in loadline.toml or loadline-baseline.toml, or a failure.";

const IMPORT_EXIT_CODES: &str = "Exit codes: 0 the entries are listed or, with --write, all of \
                                 them are records now, 2 the log has none, --write found something \
                                 to settle first, wrong usage, a mistake in loadline.toml or \
                                 loadline-baseline.toml, or a failure.";

/// What `import --help` says after the options.
const IMPORT_HELP: &str = "\
Examples:
  loadline import docs/decisions.md
  loadline import docs/edge_cases.md --status handled
  loadline import docs/edge_cases.md --status handled --write

An entry is a heading that starts with an ID, such as `### D-012. Title`, with everything below it,
or an item of a list, such as `- **E-073. Title.** Text`. The ID says of which type the record is.

An entry gets its status from a line of its own, such as `Status: accepted`, or from the headings
above it: the nearest one that is a status of its type, such as `## Open`, `## Fixed bugs` or
`## Fixed (2026)`. `## Closed` right above it stands for accepted decisions and fixed bugs. Nothing
else is guessed. What looks like another status in a title or a line of an entry is quoted, but not
every sentence about one, and only English words are known. Every line of the log that no record
would have is listed.

With --write, each entry becomes a file with exactly its text, apart from links, which are corrected
for the new folder, and the white space between blocks and in tables. The log is never changed. An
entry that is a record already, with the same text, is skipped, so running this twice is safe. If
there is a loadline-baseline.toml, records over their limits get an entry in it.

Exit codes: 0 the entries are listed or, with --write, all of them are records now, 2 the log has
none, --write found something to settle first, wrong usage, a mistake in loadline.toml or
loadline-baseline.toml, or a failure.";

const CONTEXT_EXIT_CODES: &str = "Exit codes: 0 whether or not a record applies, 2 wrong usage, a \
                                  mistake in loadline.toml or loadline-baseline.toml, or a \
                                  failure such as no Git repository.";

const SHOW_EXIT_CODES: &str = "Exit codes: 0 fine, 1 at least one ID has no record that can be \
                               printed, 2 wrong usage, a mistake in loadline.toml or \
                               loadline-baseline.toml, or a failure such as no Git repository.";

const STATUS_EXIT_CODES: &str = "Exit codes: 0 whatever it finds, because `loadline check` is what \
                                 fails, 2 wrong usage, a mistake in loadline.toml or \
                                 loadline-baseline.toml, or a failure such as no Git repository.";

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

Exit codes: 0 whether or not a record applies, 2 wrong usage, a mistake in loadline.toml or
loadline-baseline.toml, or a failure such as no Git repository.";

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

/// What a command still has to print, if anything, and its exit code.
type Outcome = Result<(Option<String>, u8), Failure>;

fn main() -> ExitCode {
    let (json, outcome) = match Cli::parse().command {
        Command::Check { json, strict } => (json, check(strict, json)),
        Command::Init { dry_run, hook } => {
            let set_up = |repo: &_, config: &_, records: &_| {
                let setup = init::plan(repo, config, records, hook)?;
                if dry_run {
                    setup.preview()
                } else {
                    setup.write(repo)
                }
            };
            (false, change(set_up))
        }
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
        Command::New {
            record_type,
            title,
            paths,
            status,
            supersedes,
        } => {
            let request = Request {
                record_type,
                title,
                paths,
                status,
                supersedes,
            };
            let create =
                |repo: &_, config: &_, records: &_| new::create(repo, config, records, &request);
            (false, change(create))
        }
        Command::Renumber { file } => {
            let renumber = |repo: &_, config: &_, records: &_| {
                renumber::renumber(repo, config, records, &file)
            };
            (false, change(renumber))
        }
        Command::Import {
            file,
            status,
            write,
        } => (false, import(&file, status.as_deref(), write)),
        Command::Show { ids, json } => (json, show(&ids, json)),
        Command::Baseline => (false, change(baseline::lower)),
        Command::Status { json } => (json, show_status(json)),
    };
    let (output, code) = match outcome {
        Ok(done) => done,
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
) -> Option<String> {
    Some(if json {
        to_json().to_string()
    } else {
        to_text()
    })
}

fn check(strict: bool, json: bool) -> Outcome {
    let own = Workspace::open()?;
    let report = check::run(&own.repo, &own.config, &own.records, strict);
    let output = write_as(json, || report.to_json(), || report.to_string());
    Ok((output, if report.passed() { 0 } else { PROBLEMS_FOUND }))
}

fn find_context(question: &Question, limit: usize, json: bool) -> Outcome {
    let own = Workspace::open()?;
    let context = context::find(&own.repo, &own.records, question).map_err(Failure::from)?;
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

fn import(file: &Path, status: Option<&str>, write: bool) -> Outcome {
    if write {
        return change(|repo, config, records| {
            logs::read(repo, config, records, file, status)?.write(repo, config, records)
        });
    }
    let own = Workspace::open()?;
    let log = logs::read(&own.repo, &own.config, &own.records, file, status)?;
    Ok((Some(log.to_text()), 0))
}

fn show_status(json: bool) -> Outcome {
    let own = Workspace::open()?;
    let status = status::find(&own.repo, &own.config, &own.records);
    let output = write_as(json, || status.to_json(), || status.to_text());
    Ok((output, 0))
}

/// Runs a command that writes, and prints its result, and all else to stderr. If the
/// result cannot be printed, it goes to stderr too, so that nobody makes the change
/// again.
fn change(work: impl FnOnce(&Repo, &Config, &Records) -> Result<Written, String>) -> Outcome {
    let own = Workspace::open()?;
    let Written {
        output,
        notes,
        is_changed,
    } = work(&own.repo, &own.config, &own.records)?;
    for note in notes {
        let _ = writeln!(io::stderr(), "{note}");
    }
    if !is_changed {
        return Ok((Some(output), 0));
    }
    write_to_stdout(&output).map_err(|error| {
        format!(
            "the change was made, so do not run this again, but its result could not be written \
             to stdout: {error}. It is:\n{output}"
        )
    })?;
    Ok((None, 0))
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

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Self {
            message,
            path: None,
            line: None,
        }
    }
}

impl From<DiscoverError> for Failure {
    fn from(error: DiscoverError) -> Self {
        error.to_string().into()
    }
}

impl From<ConfigError> for Failure {
    fn from(error: ConfigError) -> Self {
        Self {
            message: error.to_string(),
            path: Some(error.file()),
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
    match write_to_stdout(output) {
        Err(error) if error.kind() != io::ErrorKind::BrokenPipe => Err(format!(
            "could not write the report: {error}. Check where the output is being sent."
        )),
        _ => Ok(()),
    }
}

fn write_to_stdout(output: &str) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    writeln!(stdout, "{output}")?;
    stdout.flush()
}
