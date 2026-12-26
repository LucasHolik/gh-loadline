//! Finds the marks of a merge conflict that Git left in a document and that somebody
//! committed (D-050).

use std::cell::OnceCell;
use std::collections::BTreeMap;

use crate::findings::{Finding, Kind};
use crate::markdown::Outline;
use crate::records::Records;
use crate::repo::{FilePath, Repo};

const START: &str = "<<<<<<<";
const MIDDLE: &str = "=======";
const END: &str = ">>>>>>>";

/// How to settle a conflict. With the styles `diff3` and `zdiff3`, Git writes the line that
/// starts with `|||||||` too.
pub const NEXT_STEP: &str = "Keep the right lines, and remove those that start with `<<<<<<<`, \
                             `|||||||`, `=======` and `>>>>>>>`.";

/// Whether Git wrote this line to mark where a conflict starts or ends. For text in which
/// such a line has no meaning of its own, as in YAML or TOML.
pub fn is_mark(line: &str) -> bool {
    is(line, START) || is(line, END)
}

/// Whether a line is this mark, alone or with the name of a branch. A longer one is another.
fn is(line: &str, mark: &str) -> bool {
    let line = line.strip_prefix('\u{feff}').unwrap_or(line);
    let rest = line.trim_end_matches(['\r', '\n']).strip_prefix(mark);
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
}

/// The line of the first mark in a document, counting from 1. In Markdown, code between
/// fences does not count, but any other code does. There, `=======` underlines a heading,
/// and `>>>>>>>` is a quote unless it comes after such a line.
pub fn first_in(path: &FilePath, text: &str) -> Option<usize> {
    let outline = OnceCell::new();
    let is_in_fences = |place: usize| {
        path.is_markdown()
            && outline
                .get_or_init(|| Outline::parse(text))
                .is_in_fences(place)
    };
    // Those that nobody has looked at, because finding fences takes longer than the rest.
    let mut middles = Vec::new();
    let mut is_after_middle = false;
    let mut place = 0;
    for (index, line) in text.split_inclusive('\n').enumerate() {
        if is(line, MIDDLE) {
            middles.push(place);
        }
        let is_end = is(line, END);
        if is_end {
            is_after_middle |= middles.drain(..).any(|own| !is_in_fences(own));
        }
        if (is(line, START) || is_end && is_after_middle) && !is_in_fences(place) {
            return Some(index + 1);
        }
        place += line.len();
    }
    None
}

/// Describes the conflicts in files with a limit and what they import, given with the lines
/// from `first_in`, and those in records: one for each file, whatever the paths that lead to it.
pub fn check(repo: &Repo, records: &Records, loaded: Vec<(FilePath, usize)>) -> Vec<Finding> {
    let all = loaded.iter().chain(records.conflicts());
    let mut found: BTreeMap<_, _> = all
        .filter_map(|(path, line)| Some((repo.locate(path).ok()?, *line)))
        .collect();
    if !found.is_empty() {
        // If records are checked, one in the frontmatter has an error already, because
        // nothing else there can be read.
        let known = records.findings().iter();
        let known = known.filter(|own| own.kind() == Kind::RecordInvalidFrontmatter);
        for own in known {
            let file = own.path().and_then(|path| repo.locate(path).ok());
            if let Some(file) = file.filter(|file| found.get(file).copied() == own.line()) {
                found.remove(&file);
            }
        }
    }
    found
        .iter()
        .map(|(path, line)| explain(path, *line))
        .collect()
}

fn explain(path: &FilePath, line: usize) -> Finding {
    let message = format!("{path}:{line}: this line is from a merge conflict.");
    let mut next_step = format!("{NEXT_STEP} The file may have more than one conflict.");
    if path.is_markdown() {
        next_step.push_str(" If this one is only an example, put a line ``` before and after it.");
    }
    Finding::new(Kind::MergeConflict, message, next_step)
        .in_file(path.exact())
        .on_line(line)
}
