//! The setting `ignore_ids_in`: files where text like an ID is only an example, such as
//! tests and generated files (D-048).

use std::collections::HashSet;
use std::ops::Range;
use std::path::Path;

use toml::de::DeValue;

use super::{FILE, check_key};
use crate::findings::{Finding, Kind};
use crate::patterns::{self, Patterns};
use crate::repo::{FilePath, ReadError, Repo};
use crate::text::printable;

/// The name of the setting, under `[records]`.
pub const KEY: &str = "ignore_ids_in";

/// The files that the setting names.
#[derive(Default)]
pub struct IgnoredIds {
    /// Each pattern with its line.
    entries: Vec<(usize, String)>,
    patterns: Patterns,
}

impl IgnoredIds {
    /// Reads the value of the setting. `line_of` gives the line of a place in the file. An
    /// error has the place of the mistake, or nothing if it is about all of the value.
    pub fn read(
        value: &DeValue,
        line_of: impl Fn(&Range<usize>) -> usize,
    ) -> Result<Self, (Option<Range<usize>>, String)> {
        let no_list = || {
            format!(
                "`{KEY}` must be a list of paths, each in quotes, such as `{KEY} = [\"tests/**\"]`."
            )
        };
        let DeValue::Array(items) = value else {
            return Err((None, no_list()));
        };
        let mut entries = Vec::new();
        for item in items {
            let place = item.span();
            let DeValue::String(text) = item.get_ref() else {
                return Err((Some(place), no_list()));
            };
            check_key(text).map_err(|message| (Some(place.clone()), message))?;
            entries.push((line_of(&place), text.to_string()));
        }
        let texts = entries.iter().map(|(_, text)| text.as_str());
        let patterns = Patterns::new(texts).map_err(|problem| {
            let message = format!("`{KEY}` cannot be used: {problem}. Use shorter paths.");
            (None, message)
        })?;
        Ok(Self { entries, patterns })
    }

    /// Whether the setting names a file, given the path under which Git lists it, or would
    /// if it existed.
    pub fn has(&self, path: &FilePath) -> bool {
        !self.entries.is_empty() && !self.patterns.matching(path).is_empty()
    }

    /// Finds entries that name no file, so that their author does not rely on them.
    /// `folders` are those of all files that Git lists.
    pub fn review(&self, repo: &Repo, folders: &HashSet<&Path>) -> Vec<Finding> {
        if self.entries.is_empty() {
            return Vec::new();
        }
        let mut matched = HashSet::new();
        // What a sparse checkout left out is there on other machines.
        for path in repo.files().iter().chain(repo.left_out()) {
            let matches = self.patterns.matching(path).into_iter();
            matched.extend(matches.map(|(position, _)| position));
        }
        let mut findings = Vec::new();
        for (index, (line, text)) in self.entries.iter().enumerate() {
            let is_folder =
                !patterns::is_glob(text) && matches!(repo.locate(text), Err(ReadError::Folder));
            let explained = if is_folder {
                // Git lists a symlink to a folder as a file, so this comes first.
                Some(explain_folder(text, folders.contains(Path::new(text))))
            } else if matched.contains(&index) {
                self.explain_link(repo, text)
            } else {
                Some(explain_unmatched(text))
            };
            let Some((problem, next_step)) = explained else {
                continue;
            };
            let message = printable(&format!("{FILE}:{line}: \"{text}\" in `{KEY}` {problem}"));
            let finding = Finding::new(Kind::IgnoreMatchesNothing, message, printable(&next_step));
            findings.push(finding.in_file(FILE).on_line(*line));
        }
        findings
    }

    /// Explains the path of a symlink to a file that Git lists too, because its IDs count
    /// under its own path.
    fn explain_link(&self, repo: &Repo, text: &str) -> Option<(&'static str, String)> {
        if patterns::is_glob(text) {
            return None;
        }
        let real = repo.locate(text).ok()?;
        let is_listed = repo.files().binary_search(&real).is_ok();
        (is_listed && !self.has(&real)).then(|| {
            (
                "is a symlink, and the IDs in the file that it leads to still count.",
                format!("Write \"{}\" instead.", real.exact()),
            )
        })
    }
}

/// Says what to write instead of a folder. The next step is not safe to print, as below.
fn explain_folder(text: &str, is_listed: bool) -> (&'static str, String) {
    if is_listed {
        return (
            "is a folder, and matches none of the files in it.",
            format!("Write \"{text}/**\" for every file in it."),
        );
    }
    (
        "is a folder, and Loadline checks no file under that path.",
        "Correct any upper and lower case. If it is a symlink, write the path of the folder that it \
         leads to, with `/**` at the end. Otherwise, remove it from the list."
            .to_owned(),
    )
}

/// Says what to do about a path or glob that matches nothing.
fn explain_unmatched(text: &str) -> (&'static str, String) {
    let wildcards = if patterns::is_glob(text) {
        " `*` stays within one file or folder name, and `**` is any number of folders."
    } else {
        ""
    };
    (
        "matches no file.",
        format!(
            "Correct it, including upper and lower case, or remove it from the list.{wildcards} \
             Files that Git ignores, and those in submodules or symlinked folders, are not checked."
        ),
    )
}
