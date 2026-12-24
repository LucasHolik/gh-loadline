//! The `check` command: are the files that agents always load small enough?

use std::cmp::Reverse;
use std::fmt;
use std::path::Path;

use crate::imports::{Imports, Load, NotCounted, Reason};
use crate::repo::{FilePath, ReadError, Repo};
use crate::text::{printable, thousands};
use crate::tokens;

/// Entry files in any folder. Agents load them for work in that folder.
const ENTRY_NAMES: [&str; 3] = ["AGENTS.md", "CLAUDE.md", "GEMINI.md"];
/// An entry file that is only read from this one place. Copilot's documentation
/// says nothing about imports, so none are followed from it.
const COPILOT_FILE: &str = ".github/copilot-instructions.md";
const LIMIT: usize = 4_000;
/// How many files are named in one list, to keep the report short.
const MOST_NAMED: usize = 3;

/// What a check found. Displays as the text to print.
pub struct Report {
    /// Largest first.
    within_limit: Vec<Measured>,
    problems: Vec<String>,
    /// Imports that were not counted.
    notes: Vec<String>,
}

/// An entry file, with its size including imports.
struct Measured {
    path: FilePath,
    tokens: usize,
    imports: usize,
}

/// Checks every entry file in the repository.
pub fn run(repo: &Repo) -> Report {
    let mut report = Report {
        within_limit: Vec::new(),
        problems: Vec::new(),
        notes: Vec::new(),
    };
    let mut imports = Imports::new(repo);
    for path in repo.files().iter().filter(|path| is_entry_file(path)) {
        let load = match measure(repo, &mut imports, path) {
            Ok(load) => load,
            Err(error) => {
                report.problems.extend(cannot_measure(path, &error));
                continue;
            }
        };
        let measured = Measured {
            path: path.clone(),
            tokens: load.tokens(),
            imports: load.files.len() - 1,
        };
        report.notes.extend(load.not_counted.iter().map(note));
        if measured.tokens <= LIMIT {
            report.within_limit.push(measured);
        } else {
            report.problems.push(over_limit(&measured, load.files));
        }
    }
    report.within_limit.sort_by_key(|file| Reverse(file.tokens));
    report
}

/// Finds what agents load for an entry file.
fn measure(repo: &Repo, imports: &mut Imports, path: &FilePath) -> Result<Load, ReadError> {
    if path.as_ref() != Path::new(COPILOT_FILE) {
        return imports.follow(path);
    }
    let tokens = tokens::estimate(&repo.read(path)?);
    Ok(Load {
        files: vec![(path.clone(), tokens)],
        not_counted: Vec::new(),
    })
}

/// Names must match exactly, as they do for agents on Linux.
fn is_entry_file(path: &FilePath) -> bool {
    let path: &Path = path.as_ref();
    path == Path::new(COPILOT_FILE)
        || path
            .file_name()
            .is_some_and(|name| ENTRY_NAMES.iter().any(|entry| name == *entry))
}

/// Describes an entry file that is over the limit, and what to cut.
fn over_limit(file: &Measured, mut parts: Vec<(FilePath, usize)>) -> String {
    let limit = thousands(LIMIT);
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

/// Describes an entry file whose size cannot be enforced, or nothing if it is a
/// link to a folder, or was deleted a moment ago.
fn cannot_measure(path: &FilePath, error: &ReadError) -> Option<String> {
    let (reason, next_step) = match error {
        ReadError::Missing | ReadError::Folder => return None,
        ReadError::BrokenLink => (
            "it is a symlink to something that does not exist".to_owned(),
            "Correct the link or remove it.",
        ),
        ReadError::Outside => (
            "it is a symlink that leads out of the repository, which Loadline never follows"
                .to_owned(),
            "Replace it with a file, or link to a file inside the repository.",
        ),
        ReadError::Io(error) => (
            printable(&error.to_string()),
            "Check the file and its permissions.",
        ),
        ReadError::NotAFile => (
            "it is not a regular file".to_owned(),
            "Replace it with a file or remove it.",
        ),
    };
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
        let mut size = count(self.tokens, "token");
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
            format!("{} {}", file.path, file.size())
        });
        if !self.passed() {
            write!(f, "failed: {}", count(self.problems.len(), "problem"))?;
            if !within_limit.is_empty() {
                write!(f, ", within the limit: {within_limit}")?;
            }
            Ok(())
        } else if within_limit.is_empty() {
            write!(
                f,
                "ok: nothing to check, because this repository has no {} or {COPILOT_FILE} \
                 (files that Git ignores are not checked)",
                ENTRY_NAMES.join(", ")
            )
        } else {
            let limit = thousands(LIMIT);
            write!(f, "ok: {within_limit} (limit {limit}, estimated)")
        }
    }
}
