//! Reads and lowers `loadline-baseline.toml`, the sizes of files that were over
//! their limits before anyone checked them. They may stay so, but not grow. Only
//! this module knows the format.

use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;

use toml::de::DeValue;

use super::source::{self, ConfigError, Format, Source, explain_unquoted, in_order, positive};
use crate::findings::{Finding, Kind};
use crate::frontmatter;
use crate::repo::{Change, FilePath, Repo};
use crate::text::printable;

/// The path of the baseline from the top of the repository.
pub const FILE: &str = "loadline-baseline.toml";
const FORMAT: Format = Format {
    file: FILE,
    table: "files",
    line_name: "An entry",
    keys: &["version", "files"],
    about_keys: "The only keys are `version` and `files`, and the size of each file goes under \
                 `[files]`.",
};

/// The files that may be over their limits, each with the size that it may have.
pub struct Baseline {
    text: String,
    entries: Vec<Entry>,
    /// The position of the entry of each file.
    by_path: HashMap<FilePath, usize>,
}

/// What the baseline says about one file.
pub struct Entry {
    pub path: FilePath,
    /// The most tokens that the file may have.
    pub tokens: usize,
    pub line: usize,
    /// The places of the path and the number in the text.
    key: Range<usize>,
    value: Range<usize>,
}

impl Baseline {
    /// Reads the baseline, if there is one.
    pub fn load(repo: &Repo) -> Result<Option<Self>, ConfigError> {
        let Some(contents) = source::read(repo, &FORMAT)? else {
            return Ok(None);
        };
        let is_listed = |path: &FilePath| {
            repo.files().binary_search(path).is_ok() || repo.left_out().contains(path)
        };
        let entries = parse(&contents, is_listed)?;
        let paths = entries.iter().map(|own| own.path.clone());
        Ok(Some(Self {
            by_path: paths.zip(0..).collect(),
            // All of it is valid, because it could be parsed.
            text: String::from_utf8_lossy(&contents).into_owned(),
            entries,
        }))
    }

    /// Every entry, in the order of the file.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The most tokens that a file may have, if it has an entry.
    pub fn tokens_for(&self, path: &FilePath) -> Option<usize> {
        Some(self.entries[*self.by_path.get(path)?].tokens)
    }

    /// A warning if other people will not have this file.
    pub fn explain_ignored(&self, repo: &Repo) -> Option<Finding> {
        let path = FilePath::from_the_top(Path::new(FILE));
        if repo.files().binary_search(&path).is_ok() {
            return None;
        }
        let message = format!(
            "Git ignores {FILE}, or has it with other upper and lower case letters, so on other \
             machines the check may fail for the files in it."
        );
        let next_step = "Commit it with exactly this name.";
        Some(Finding::new(Kind::BaselineIgnored, message, next_step).in_file(FILE))
    }

    /// Writes the file with these sizes, one for each entry in the same order, or
    /// nothing to remove it. None is ever raised. Everything else in the file stays
    /// as it is, such as comments, unless it is on the line of an entry that goes.
    /// The error is safe to print, and then nothing was changed.
    pub fn lower(&self, repo: &Repo, sizes: &[Option<usize>]) -> Result<(), String> {
        let sizes = self.entries.iter().zip(sizes);
        let new: Vec<_> = sizes
            .map(|(own, new)| (own, new.map(|tokens| tokens.min(own.tokens))))
            .collect();
        let text = &self.text;
        let mut changed = String::with_capacity(text.len());
        let mut done = 0;
        for &(entry, tokens) in &new {
            let (place, number) = match tokens {
                Some(tokens) if tokens == entry.tokens => continue,
                Some(tokens) => (entry.value.clone(), tokens.to_string()),
                None => (whole_line(text, entry)?, String::new()),
            };
            changed.push_str(&text[done..place.start]);
            changed.push_str(&number);
            done = place.end;
        }
        changed.push_str(&text[done..]);

        // Read back, because a wrong number here would hide a file that grew.
        let kept = new.iter().filter_map(|&(own, new)| Some((&own.path, new?)));
        let found = parse(changed.as_bytes(), |_| true).map_err(|error| {
            format!("the new {FILE} would not be valid, so nothing was changed. {error}")
        })?;
        if !kept.eq(found.iter().map(|own| (&own.path, own.tokens))) {
            return Err(format!(
                "{FILE} is written in a way that Loadline cannot change, so nothing was changed. \
                 {ONE_LINE_EACH}"
            ));
        }
        repo.write(&[Change::Replace {
            path: &FilePath::from_the_top(Path::new(FILE)),
            old: self.text.as_bytes(),
            new: changed.as_bytes(),
        }])
    }

    /// The comment on the line of an entry, which goes with it. Safe to print.
    pub fn comment_of(&self, entry: &Entry) -> Option<String> {
        let rest = self.text[entry.value.end..].lines().next()?.trim();
        rest.starts_with('#').then(|| printable(rest))
    }
}

const ONE_LINE_EACH: &str = "Write each entry on a line of its own below `[files]`, such as \
                             `\"docs/plan.md\" = 5000`.";

/// The place of the line that has an entry, with its end.
fn whole_line(text: &str, entry: &Entry) -> Result<Range<usize>, String> {
    let start = text[..entry.key.start].rfind('\n').map_or(0, |end| end + 1);
    let rest = &text[entry.value.end..];
    let length = rest.find('\n').map_or(rest.len(), |end| end + 1);
    let after = rest[..length].trim();
    if !text[start..entry.key.start].trim().is_empty()
        || !(after.is_empty() || after.starts_with('#'))
    {
        return Err(format!(
            "{FILE}:{}: Loadline cannot remove the entry of {}, because there is more on its \
             line. Nothing was changed. {ONE_LINE_EACH}",
            entry.line, entry.path
        ));
    }
    Ok(start..entry.value.end + length)
}

/// Reads the text of the file. `is_listed` says whether a path is that of a file.
fn parse(
    contents: &[u8],
    is_listed: impl Fn(&FilePath) -> bool,
) -> Result<Vec<Entry>, ConfigError> {
    let source = Source::new(&FORMAT, contents)?;
    // Two branches that both lower it often meet in one.
    if let Some(line) = source.text().lines().position(frontmatter::is_conflict) {
        let message = "this is a merge conflict. Keep one line for each file, with the lower \
                       number if there are two, and remove the marks. Then run `loadline check`.";
        return Err(ConfigError::new(FILE, Some(line + 1), message));
    }
    let document = source.parse()?;
    let mut entries = Vec::new();
    for (key, value) in in_order(&document) {
        match key.get_ref().as_ref() {
            "version" => {}
            "files" => {
                let DeValue::Table(files) = value.get_ref() else {
                    let message = "`files` must be a table. Write `[files]` on a line of its own, \
                                   and below it a line such as `\"docs/plan.md\" = 5000` for each \
                                   file.";
                    return Err(source.error_at(&key.span(), message));
                };
                for (key, value) in in_order(files) {
                    let (place, name) = (key.span(), key.get_ref().as_ref());
                    let is_quoted = source.is_quoted(&place);
                    let read = || {
                        let path = path(name, is_quoted, value.get_ref(), &is_listed)?;
                        Ok((path, size(name, value.get_ref())?))
                    };
                    let (path, tokens) =
                        read().map_err(|message: String| source.error_at(&place, message))?;
                    entries.push(Entry {
                        path,
                        tokens,
                        line: source.line_of(&place),
                        key: place,
                        value: value.span(),
                    });
                }
            }
            _ => return Err(source.unknown_key(key)),
        }
    }
    Ok(entries)
}

/// Reads the path of an entry, or explains what is wrong with it. A file may have a
/// name with a wildcard or brace, as templates of projects do, so only what cannot be
/// a path of any file is a mistake, or what is probably one and names no file here.
fn path(
    key: &str,
    is_quoted: bool,
    value: &DeValue,
    is_listed: impl Fn(&FilePath) -> bool,
) -> Result<FilePath, String> {
    if !is_quoted && let Some(message) = explain_unquoted(key, value, FORMAT.table) {
        return Err(message);
    }
    let mistake = |problem: &str| Err(format!("\"{key}\" {problem}"));
    if key.is_empty() {
        return mistake(
            "is an empty path. Write the path of a file from the top of the repository.",
        );
    }
    if key.starts_with('/') {
        return mistake(
            "starts with a slash. Remove it. Every path starts from the top of the repository.",
        );
    }
    if key.split('/').any(|part| ["", ".", ".."].contains(&part)) {
        return mistake(
            "is not the plain path of a file. Write it from the top of the repository, without \
             `.`, `..`, two slashes in a row or one at the end.",
        );
    }
    let path = FilePath::from_the_top(Path::new(key));
    if key.contains('*') && !is_listed(&path) {
        return mistake(
            "has a wildcard, but each entry is for one file. Write one line for each, with its \
             exact path.",
        );
    }
    let is_strange = |letter: char| letter == '\\' || letter.is_control();
    if key.contains(is_strange) && !is_listed(&path) {
        return mistake(
            "has a backslash, or a control character that was made from one. Separate folders \
             with forward slashes on every platform.",
        );
    }
    Ok(path)
}

/// Reads the size in an entry, or explains what is wrong with it.
fn size(key: &str, value: &DeValue) -> Result<usize, String> {
    positive(value).map_err(|actual| {
        format!(
            "the size of \"{key}\" is {actual}. It must be a whole number of tokens above zero, \
             written without quotes, such as 5000."
        )
    })
}
