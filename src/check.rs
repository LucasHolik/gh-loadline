//! The `check` command: are the files that agents always load small enough?

use std::cmp::Reverse;
use std::fmt;
use std::path::Path;

use crate::repo::{FilePath, ReadError, Repo};
use crate::text::{printable, thousands};
use crate::tokens;

/// Entry files in any folder. Agents load them for work in that folder.
const ENTRY_NAMES: [&str; 3] = ["AGENTS.md", "CLAUDE.md", "GEMINI.md"];
/// An entry file that is only read from this one place.
const COPILOT_FILE: &str = ".github/copilot-instructions.md";
const LIMIT: usize = 4_000;
/// How many files within the limit are named, to keep a passing report short.
const MOST_NAMED: usize = 3;

/// What a check found. Displays as the text to print.
pub struct Report {
    /// Largest first.
    within_limit: Vec<(FilePath, usize)>,
    problems: Vec<String>,
}

/// Checks every entry file in the repository.
pub fn run(repo: &Repo) -> Report {
    let mut report = Report {
        within_limit: Vec::new(),
        problems: Vec::new(),
    };
    for path in repo.files().iter().filter(|path| is_entry_file(path)) {
        match repo.read(path).map(|contents| tokens::estimate(&contents)) {
            Ok(size) if size <= LIMIT => report.within_limit.push((path.clone(), size)),
            Ok(size) => report.problems.push(format!(
                "{path} is {}, over the limit of {} (estimated). Shorten it, or move detail that \
                 is not needed for every task into other files and mention them by path.",
                describe(size),
                thousands(LIMIT)
            )),
            Err(error) => report.problems.extend(cannot_measure(path, &error)),
        }
    }
    report.within_limit.sort_by_key(|&(_, size)| Reverse(size));
    report
}

/// Names must match exactly, as they do for agents on Linux.
fn is_entry_file(path: &FilePath) -> bool {
    let path: &Path = path.as_ref();
    path == Path::new(COPILOT_FILE)
        || path
            .file_name()
            .is_some_and(|name| ENTRY_NAMES.iter().any(|entry| name == *entry))
}

fn describe(size: usize) -> String {
    let unit = if size == 1 { "token" } else { "tokens" };
    format!("{} {unit}", thousands(size))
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

    /// Lists the largest files within the limit, and counts the rest.
    fn within_limit(&self) -> String {
        let named = self.within_limit.iter().take(MOST_NAMED);
        let mut list = named
            .map(|(path, size)| format!("{path} {}", describe(*size)))
            .collect::<Vec<_>>()
            .join(", ");
        if self.within_limit.len() > MOST_NAMED {
            let more = self.within_limit.len() - MOST_NAMED;
            list.push_str(&format!(" and {} more", thousands(more)));
        }
        list
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let within_limit = self.within_limit();
        if self.passed() {
            return if within_limit.is_empty() {
                write!(
                    f,
                    "ok: nothing to check, because this repository has no {} or {COPILOT_FILE} \
                     (files that Git ignores are not checked)",
                    ENTRY_NAMES.join(", ")
                )
            } else {
                let limit = thousands(LIMIT);
                write!(f, "ok: {within_limit} (limit {limit}, estimated)")
            };
        }
        for problem in &self.problems {
            writeln!(f, "error: {problem}")?;
        }
        let count = self.problems.len();
        let unit = if count == 1 { "problem" } else { "problems" };
        write!(f, "failed: {count} {unit}")?;
        if !within_limit.is_empty() {
            write!(f, ", within the limit: {within_limit}")?;
        }
        Ok(())
    }
}
