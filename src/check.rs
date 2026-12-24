//! The `check` command: is every file that has a limit small enough?

use std::cmp::Reverse;
use std::fmt;

use crate::config::{Config, Limit};
use crate::entry;
use crate::imports::{Imports, Load, NotCounted, Reason};
use crate::repo::{FilePath, ReadError, Repo};
use crate::text::{printable, thousands};
use crate::tokens;

/// How many files are named in one list, to keep the report short.
const MOST_NAMED: usize = 3;

/// What a check found. Displays as the text to print.
pub struct Report {
    /// Nearest to its limit first.
    within_limit: Vec<Measured>,
    /// Whether some of the files measured have different limits, so that each
    /// has to be named with its own.
    limits_differ: bool,
    problems: Vec<String>,
    /// What does not fail the check, but may surprise.
    notes: Vec<String>,
    binary_files_skipped: usize,
    has_config: bool,
}

/// A file with its size, which includes imports if agents load them with it.
struct Measured {
    path: FilePath,
    tokens: usize,
    imports: usize,
    limit: usize,
}

/// Checks every file in the repository that has a limit.
pub fn run(repo: &Repo, config: &Config) -> Report {
    let mut report = Report {
        within_limit: Vec::new(),
        limits_differ: false,
        problems: Vec::new(),
        notes: config.notes().to_vec(),
        binary_files_skipped: 0,
        has_config: config.has_file(),
    };
    let mut imports = Imports::new(repo);
    let mut first_limit = None;
    for path in repo.files() {
        let Some(limit) = config.limit_for(path) else {
            continue;
        };
        let load = match measure(repo, &mut imports, path, &limit) {
            Ok(Some(load)) => load,
            Ok(None) => {
                report.binary_files_skipped += 1;
                continue;
            }
            Err(error) => {
                report.problems.extend(cannot_measure(path, &error));
                continue;
            }
        };
        let measured = Measured {
            path: path.clone(),
            tokens: load.tokens(),
            imports: load.files.len() - 1,
            limit: limit.tokens,
        };
        report.limits_differ |= *first_limit.get_or_insert(limit.tokens) != limit.tokens;
        report.notes.extend(load.not_counted.iter().map(note));
        if measured.tokens <= measured.limit {
            report.within_limit.push(measured);
        } else {
            report.problems.push(over_limit(&measured, load.files));
        }
    }
    // Compares the shares of the limits, without dividing. Where all limits are
    // the same, this puts the largest file first.
    report.within_limit.sort_by(|a, b| {
        let share = |file: &Measured, other: &Measured| file.tokens as u128 * other.limit as u128;
        share(b, a).cmp(&share(a, b))
    });
    report
}

/// Finds what agents load along with a file, including the file itself. Gives
/// nothing for a binary file that only a glob matched: a key such as `docs/**`
/// is about the documents, not the images among them.
fn measure(
    repo: &Repo,
    imports: &mut Imports,
    path: &FilePath,
    limit: &Limit,
) -> Result<Option<Load>, ReadError> {
    if entry::loads_imports(path) {
        return imports.follow(path).map(Some);
    }
    let contents = repo.read(path)?;
    if !limit.is_exact && tokens::is_binary(&contents) {
        return Ok(None);
    }
    Ok(Some(Load {
        files: vec![(path.clone(), tokens::estimate(&contents))],
        not_counted: Vec::new(),
    }))
}

/// Describes a file that is over its limit, and what to cut.
fn over_limit(file: &Measured, mut parts: Vec<(FilePath, usize)>) -> String {
    let limit = thousands(file.limit);
    let problem = format!(
        "{} is {}, over the limit of {limit} (estimated).",
        file.path,
        file.size()
    );
    if file.imports == 0 {
        return format!(
            "{problem} Shorten it, or move detail that is not needed for every task into other \
             files and mention them by path."
        );
    }
    parts.sort_by_key(|&(_, tokens)| Reverse(tokens));
    let largest = list(&parts, |(path, tokens)| {
        format!("{path} {}", count(*tokens, "token"))
    });
    format!(
        "{problem} It loads {largest}. Shorten them, or put backticks around the path of an import \
         that is not needed for every task, so that agents open it only when they need it."
    )
}

/// Such as `1 token` or `2,000 tokens`.
fn count(number: usize, unit: &str) -> String {
    let plural = if number == 1 { "" } else { "s" };
    format!("{} {unit}{plural}", thousands(number))
}

/// Names the first few items, and counts the rest.
fn list<T>(items: &[T], describe: impl Fn(&T) -> String) -> String {
    let named: Vec<_> = items.iter().take(MOST_NAMED).map(describe).collect();
    let mut list = named.join(", ");
    if items.len() > MOST_NAMED {
        let more = items.len() - MOST_NAMED;
        list.push_str(&format!(" and {} more", thousands(more)));
    }
    list
}

/// Says why an import was not counted, and what to do about it.
fn note(left_out: &NotCounted) -> String {
    let (reason, next_step) = match &left_out.reason {
        Reason::Missing => (
            "the file does not exist".to_owned(),
            "Correct the path, or put backticks around it if it is not an import.",
        ),
        Reason::BrokenLink => (
            "it leads to a symlink whose target does not exist".to_owned(),
            "Correct the link or remove the import.",
        ),
        Reason::Backslash => (
            "agents do not follow a path with a backslash, except before a space".to_owned(),
            "Use forward slashes.",
        ),
        Reason::Home => (
            "it is in the home folder, and Loadline reads only this repository".to_owned(),
            "Agents that load it use more than the size shown.",
        ),
        Reason::Outside => (
            "it is outside this repository, where Loadline never reads".to_owned(),
            "Agents that load it use more than the size shown.",
        ),
        Reason::TooDeep { entry, most } => (
            format!(
                "it is {} imports away from {entry}, and agents follow only {most}",
                most + 1
            ),
            "Import it from a file nearer to that one if agents need it.",
        ),
        Reason::Binary => (
            "it is a binary file".to_owned(),
            "Remove the @ to only mention it.",
        ),
        Reason::NotAFile => (
            "it is not a regular file".to_owned(),
            "Replace it with a file or remove the import.",
        ),
        Reason::Unreadable(error) => (
            format!("it cannot be read: {}", printable(error)),
            "Check the file and its permissions.",
        ),
    };
    format!(
        "{} imports @{}, which is not counted: {reason}. {next_step}",
        left_out.file,
        printable(&left_out.import)
    )
}

/// Describes a file whose limit cannot be enforced, or nothing if it is a link
/// to a folder, or was deleted a moment ago.
fn cannot_measure(path: &FilePath, error: &ReadError) -> Option<String> {
    if matches!(error, ReadError::Missing | ReadError::Folder) {
        return None;
    }
    let (reason, next_step) = error.explain();
    Some(format!("{path} cannot be measured: {reason}. {next_step}"))
}

impl Report {
    pub fn passed(&self) -> bool {
        self.problems.is_empty()
    }
}

impl Measured {
    /// Such as `2,000 tokens with 1 import`.
    fn size(&self) -> String {
        self.with_imports(count(self.tokens, "token"))
    }

    /// Such as `2,000 of 4,000 tokens with 1 import`.
    fn size_and_limit(&self) -> String {
        let (tokens, limit) = (thousands(self.tokens), count(self.limit, "token"));
        self.with_imports(format!("{tokens} of {limit}"))
    }

    fn with_imports(&self, mut size: String) -> String {
        if self.imports > 0 {
            size.push_str(&format!(" with {}", count(self.imports, "import")));
        }
        size
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for problem in &self.problems {
            writeln!(f, "error: {problem}")?;
        }
        for note in &self.notes {
            writeln!(f, "note: {note}")?;
        }
        let within_limit = list(&self.within_limit, |file| {
            let size = if self.limits_differ {
                file.size_and_limit()
            } else {
                file.size()
            };
            format!("{} {size}", file.path)
        });
        let skipped = (self.binary_files_skipped > 0).then(|| {
            let files = count(self.binary_files_skipped, "binary file");
            format!("{files} skipped")
        });
        if !self.passed() {
            write!(f, "failed: {}", count(self.problems.len(), "problem"))?;
            if !within_limit.is_empty() {
                let limit = if self.limits_differ {
                    "their limits"
                } else {
                    "the limit"
                };
                write!(f, ", within {limit}: {within_limit}")?;
            }
            return skipped.map_or(Ok(()), |skipped| write!(f, " ({skipped})"));
        }
        let mut details = Vec::new();
        match self.within_limit.first() {
            None => {
                let names = entry::NAMES.join(", ");
                write!(
                    f,
                    "ok: nothing to check, because this repository has no {names} or {}",
                    entry::COPILOT_FILE
                )?;
                if self.has_config {
                    f.write_str(", and no text file matches a limit in loadline.toml")?;
                }
                details.push("files that Git ignores are not checked".to_owned());
            }
            Some(file) => {
                write!(f, "ok: {within_limit}")?;
                if !self.limits_differ {
                    details.push(format!("limit {}", thousands(file.limit)));
                }
                details.push("estimated".to_owned());
            }
        }
        details.extend(skipped);
        write!(f, " ({})", details.join(", "))
    }
}
