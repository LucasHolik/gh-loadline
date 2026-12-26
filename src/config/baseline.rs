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

/// A file that is larger because of what Loadline itself has just written, in the file or
/// in one that agents load with it. The sizes are those that count, in tokens.
pub struct Growth {
    pub path: FilePath,
    pub limit: usize,
    /// Zero if there was no such file.
    pub before: usize,
    /// The size now, without what it loads that has an error of its own from before.
    pub after: usize,
}

/// An entry that got room for that.
pub struct Raised {
    pub path: FilePath,
    /// Nothing if it had none.
    pub old: Option<usize>,
    pub new: usize,
}

/// What a new baseline starts with.
const NEW_FILE: &str = "\
# Files that were over their limits when Loadline was set up here, each with the most
# tokens that it may have. They may stay that long, but not grow, and `loadline check`
# fails if one does. After you shorten one, run `loadline baseline`, which lowers its
# number. Shorten files rather than add or raise a number, unless a person agrees.
version = 1

[files]
";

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
        // All of it is valid, because it could be parsed.
        let text = String::from_utf8_lossy(&contents).into_owned();
        Ok(Some(Self::new(text, entries)))
    }

    /// The text of a new file with an entry for each of these files. The error is safe to
    /// print.
    pub fn first(files: &[(&FilePath, usize)]) -> Result<String, String> {
        let empty = Self::parse(NEW_FILE.to_owned()).map_err(|error| error.to_string())?;
        empty.with(files)
    }

    fn parse(text: String) -> Result<Self, ConfigError> {
        let entries = parse(text.as_bytes(), |_| true)?;
        Ok(Self::new(text, entries))
    }

    fn new(text: String, entries: Vec<Entry>) -> Self {
        let paths = entries.iter().map(|own| own.path.clone());
        Self {
            by_path: paths.zip(0..).collect(),
            text,
            entries,
        }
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
        let sizes = sizes.map(|(own, new)| new.map(|tokens| tokens.min(own.tokens)));
        let changed = self.with_sizes(&sizes.collect::<Vec<_>>())?;
        repo.write(&[Change::Replace {
            path: &FilePath::from_the_top(Path::new(FILE)),
            old: self.text.as_bytes(),
            new: changed.as_bytes(),
        }])
    }

    /// The text of the file with room for what Loadline itself has just written, and what
    /// became of each entry. This is the only way in which a command raises an entry
    /// (D-043), and only `init` may use it.
    ///
    /// It holds these limits, whatever the caller asks. Room is only for a file that was
    /// allowed its size before, or did not exist, and is not allowed the new one. It is
    /// exactly `after`: the size that the file has now, or less for a new CLAUDE.md that
    /// loads an AGENTS.md with an error from before. So no error of that time goes away.
    pub fn with_room_for_own_text(
        &self,
        grown: &[Growth],
    ) -> Result<(String, Vec<Raised>), String> {
        let mut sizes: Vec<_> = self.entries.iter().map(|own| Some(own.tokens)).collect();
        let mut added = Vec::new();
        let mut raised = Vec::new();
        for own in grown {
            let index = self.by_path.get(&own.path).copied();
            let old = index.map(|index| self.entries[index].tokens);
            let allowed = own.limit.max(old.unwrap_or(0));
            if own.before > allowed || own.after <= allowed {
                continue;
            }
            match index {
                Some(index) => sizes[index] = Some(own.after),
                None => added.push((&own.path, own.after)),
            }
            raised.push(Raised {
                path: own.path.clone(),
                old,
                new: own.after,
            });
        }
        let text = self.with_sizes(&sizes)?;
        if added.is_empty() {
            return Ok((text, raised));
        }
        let changed = Self::parse(text).map_err(|error| error.to_string())?;
        Ok((changed.with(&added)?, raised))
    }

    /// The text of the file with these sizes, one for each entry in the same order, or
    /// nothing to remove it.
    fn with_sizes(&self, sizes: &[Option<usize>]) -> Result<String, String> {
        let new: Vec<_> = self.entries.iter().zip(sizes.iter().copied()).collect();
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
        Ok(changed)
    }

    /// The text of the file, which `with` changes.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The text of the file with an entry for each of these files, which must have none,
    /// with its size. Everything else stays as it is. The error is safe to print.
    pub fn with(&self, new: &[(&FilePath, usize)]) -> Result<String, String> {
        let text = &self.text;
        let is_table = |line: &str| {
            let line = line.split('#').next().unwrap_or_default();
            line.split_ascii_whitespace().collect::<String>() == "[files]"
        };
        let line_end = if text.contains("\r\n") { "\r\n" } else { "\n" };
        // After the last entry, or else after the line that starts the table.
        let mut place = 0;
        let mut lines = text.split_inclusive('\n');
        let after = match self.entries.iter().map(|own| own.value.end).max() {
            Some(last) => text[last..].find('\n').map(|end| last + end + 1),
            None => lines.find_map(|line| {
                place += line.len();
                (line.ends_with('\n') && is_table(line)).then_some(place)
            }),
        };
        let (before, rest) = text.split_at(after.unwrap_or(text.len()));
        let mut changed = before.to_owned();
        if !before.is_empty() && !before.ends_with('\n') {
            changed.push_str(line_end);
        }
        if self.entries.is_empty() && after.is_none() && !text.lines().any(is_table) {
            changed.push_str(line_end);
            changed.push_str("[files]");
            changed.push_str(line_end);
        }
        for (path, tokens) in new {
            changed.push_str(&line_for(path, *tokens));
            changed.push_str(line_end);
        }
        changed.push_str(rest);

        let found = parse(changed.as_bytes(), |_| true).unwrap_or_default();
        let expected = self.entries.iter().map(|own| (&own.path, own.tokens));
        let expected = expected.chain(new.iter().copied());
        if !expected.eq(found.iter().map(|own| (&own.path, own.tokens))) {
            return Err(format!(
                "{FILE} is written in a way to which Loadline cannot add an entry. {ONE_LINE_EACH}"
            ));
        }
        Ok(changed)
    }

    /// The comment on the line of an entry, which goes with it. Safe to print.
    pub fn comment_of(&self, entry: &Entry) -> Option<String> {
        let rest = self.text[entry.value.end..].lines().next()?.trim();
        rest.starts_with('#').then(|| printable(rest))
    }
}

/// The line for a file, without its end.
pub fn line_for(path: &FilePath, tokens: usize) -> String {
    let mut key = String::new();
    for letter in path.exact().chars() {
        match letter {
            '"' | '\\' => key.extend(['\\', letter]),
            _ if letter.is_control() => key.push_str(&format!("\\u{:04X}", u32::from(letter))),
            _ => key.push(letter),
        }
    }
    format!("\"{key}\" = {tokens}")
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever it is asked, it makes room only for what a file grew.
    #[test]
    fn an_entry_is_raised_only_for_own_text() {
        let text = "version = 1\n[files]\n\"a.md\" = 500 # why\n\"b.md\" = 90\n";
        let baseline = Baseline::parse(text.to_owned()).unwrap();
        let growth = |path: &str, before, after| Growth {
            path: FilePath::from_the_top(Path::new(path)),
            limit: 100,
            before,
            after,
        };
        let raise = |growth: Growth| {
            let (text, raised) = baseline.with_room_for_own_text(&[growth]).unwrap();
            let raised: Vec<_> = raised.iter().map(|own| (own.old, own.new)).collect();
            (text, raised)
        };
        for unchanged in [
            // Over what it may have already, with an entry and without.
            growth("a.md", 501, 550),
            growth("c.md", 101, 150),
            // Within its entry, and within its limit.
            growth("a.md", 450, 500),
            growth("c.md", 50, 100),
            growth("b.md", 50, 100),
        ] {
            assert_eq!(raise(unchanged), (text.to_owned(), vec![]));
        }
        let (new, raised) = raise(growth("a.md", 490, 540));
        assert_eq!(new, text.replace("500", "540"));
        assert_eq!(raised, [(Some(500), 540)]);
        let (new, raised) = raise(growth("b.md", 90, 101));
        assert_eq!(new, text.replace("90", "101"));
        assert_eq!(raised, [(Some(90), 101)]);
        let (new, raised) = raise(growth("c.md", 100, 101));
        assert_eq!(new, text.to_owned() + "\"c.md\" = 101\n");
        assert_eq!(raised, [(None, 101)]);
    }

    /// Linux allows almost anything in the name of a folder.
    #[test]
    fn a_line_for_a_file_reads_back_as_the_same_path() {
        for name in [
            "a.md",
            "a\"b\"/c.md",
            "a\\u0041\\.md",
            "é # [x] = 1\t.md",
            "\u{1}\u{7f}",
        ] {
            let path = FilePath::from_the_top(Path::new(name));
            let text = format!("version = 1\n[files]\n{}\n", line_for(&path, 12));
            let found = parse(text.as_bytes(), |_| true).map_err(|own| own.to_string());
            let found: Vec<_> = found.unwrap().into_iter().collect();
            assert_eq!(found.len(), 1, "{text}");
            assert_eq!((&found[0].path, found[0].tokens), (&path, 12), "{text}");
        }
    }
}
