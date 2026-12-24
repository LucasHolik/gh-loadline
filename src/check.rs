//! The `check` command: are the files that agents always load small enough?

use std::fmt;

use crate::repo::{ReadError, Repo};
use crate::text::{printable, thousands};
use crate::tokens;

const ENTRY_FILES: [&str; 2] = ["AGENTS.md", "CLAUDE.md"];
const LIMIT: usize = 4_000;

/// What a check found. Displays as the text to print.
pub struct Report {
    within_limit: Vec<String>,
    problems: Vec<String>,
}

/// Checks the entry files at the top of the repository.
pub fn run(repo: &Repo) -> Report {
    let mut report = Report {
        within_limit: Vec::new(),
        problems: Vec::new(),
    };
    for name in ENTRY_FILES {
        match repo.read(name).map(|contents| tokens::estimate(&contents)) {
            Ok(size) if size <= LIMIT => report
                .within_limit
                .push(format!("{name} {}", describe(size))),
            Ok(size) => report.problems.push(format!(
                "{name} is {}, over the limit of {} (estimated). Shorten it, or move detail that \
                 is not needed for every task into other files and mention them by path.",
                describe(size),
                thousands(LIMIT)
            )),
            Err(error) => report.problems.extend(cannot_measure(name, &error)),
        }
    }
    report
}

fn describe(size: usize) -> String {
    let unit = if size == 1 { "token" } else { "tokens" };
    format!("{} {unit}", thousands(size))
}

/// Describes an entry file whose size cannot be enforced, or nothing if there is
/// no entry file with this name.
fn cannot_measure(name: &str, error: &ReadError) -> Option<String> {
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
    Some(format!("{name} cannot be measured: {reason}. {next_step}"))
}

impl Report {
    pub fn passed(&self) -> bool {
        self.problems.is_empty()
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let within_limit = self.within_limit.join(", ");
        if self.passed() {
            return if within_limit.is_empty() {
                write!(
                    f,
                    "ok: nothing to check, because there is no {} at the top of this repository",
                    ENTRY_FILES.join(" or ")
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
