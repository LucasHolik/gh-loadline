//! Reads `loadline.toml` from the top of the repository, and decides which
//! limit applies to a file.

use std::cmp::Reverse;
use std::collections::HashSet;
use std::fmt;
use std::ops::Range;
use std::path::Path;

use globset::{Glob, GlobBuilder, GlobSet};
use toml::Spanned;
use toml::de::{DeTable, DeValue};

use crate::entry;
use crate::repo::{FilePath, ReadError, Repo};
use crate::text::printable;

const FILE: &str = "loadline.toml";
/// The version of the file's format, not of Loadline.
const VERSION: usize = 1;
const KEYS: [&str; 2] = ["version", "limits"];
/// The limit in tokens for each entry file, unless the config sets another.
const DEFAULT_LIMIT: usize = 4_000;

/// The settings of a repository: its own from `loadline.toml`, and the defaults.
pub struct Config {
    /// The path or glob of each rule.
    keys: GlobSet,
    /// In the order of `keys`.
    rules: Vec<Rule>,
    notes: Vec<String>,
    has_file: bool,
}

/// The limit that applies to a file.
pub struct Limit {
    pub tokens: usize,
    /// Whether a key names this one file, rather than matching it with a glob.
    pub is_exact: bool,
}

/// Why the config cannot be used. Displays as the place, the problem and the
/// next step.
#[derive(Debug)]
pub struct ConfigError {
    line: Option<usize>,
    message: String,
}

/// A limit and what decides between several for one file. The greatest wins, by
/// the fields in this order.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Rule {
    kind: Kind,
    /// How many characters of the key are not wildcards.
    literals: usize,
    is_from_user: bool,
    tokens: Reverse<usize>,
}

/// What a key says about the files it matches, least specific first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    /// Their folder, or part of their name.
    Glob,
    /// Their whole name, as in `**/AGENTS.md`.
    NamedGlob,
    Path,
}

/// One line of the `[limits]` table.
struct Entry {
    line: usize,
    key: String,
    tokens: usize,
}

impl Config {
    /// Reads the config, or gives the defaults if there is none.
    pub fn load(repo: &Repo) -> Result<Self, ConfigError> {
        match repo.read(FILE) {
            Ok(contents) => {
                let entries = parse(&contents)?;
                let notes = notes(repo, &entries);
                Self::new(entries, notes, true)
            }
            Err(ReadError::Missing) => Self::new(Vec::new(), Vec::new(), false),
            Err(error) => {
                let (reason, next_step) = error.explain();
                Err(ConfigError {
                    line: None,
                    message: format!("cannot be read: {reason}. {next_step}"),
                })
            }
        }
    }

    fn new(entries: Vec<Entry>, notes: Vec<String>, has_file: bool) -> Result<Self, ConfigError> {
        let in_any_folder = entry::NAMES.map(|name| format!("**/{name}"));
        let defaults = in_any_folder
            .into_iter()
            .chain([entry::COPILOT_FILE.to_owned()])
            .map(|key| (key, DEFAULT_LIMIT, false));
        let own = entries
            .into_iter()
            .map(|entry| (entry.key, entry.tokens, true));
        let (globs, rules): (Vec<_>, Vec<_>) = defaults
            .chain(own)
            .map(|(key, tokens, is_from_user)| (glob(&key), Rule::new(&key, tokens, is_from_user)))
            .unzip();
        let globs: Result<Vec<_>, _> = globs.into_iter().collect();
        let keys = globs.and_then(GlobSet::new).map_err(|error| ConfigError {
            line: None,
            message: format!(
                "has globs that cannot be used together: {}. Use fewer or shorter ones.",
                error.kind()
            ),
        })?;
        Ok(Self {
            keys,
            rules,
            notes,
            has_file,
        })
    }

    /// The limit that applies to a file, if any. The most specific key wins.
    pub fn limit_for(&self, path: &FilePath) -> Option<Limit> {
        let matches = self.keys.matches(path).into_iter();
        let rule = matches.map(|index| self.rules[index]).max()?;
        Some(Limit {
            tokens: rule.tokens.0,
            is_exact: rule.kind == Kind::Path,
        })
    }

    /// Settings that may not do what their author meant, as text to print.
    pub fn notes(&self) -> &[String] {
        &self.notes
    }

    /// Whether the repository has a config, rather than only the defaults.
    pub fn has_file(&self) -> bool {
        self.has_file
    }
}

impl Rule {
    fn new(key: &str, tokens: usize, is_from_user: bool) -> Self {
        let name = key.rsplit('/').next().unwrap_or(key);
        let kind = if !key.contains('*') {
            Kind::Path
        } else if !name.contains('*') {
            Kind::NamedGlob
        } else {
            Kind::Glob
        };
        Self {
            kind,
            literals: key.chars().filter(|&character| character != '*').count(),
            is_from_user,
            tokens: Reverse(tokens),
        }
    }
}

fn notes(repo: &Repo, entries: &[Entry]) -> Vec<String> {
    let files: HashSet<&Path> = repo.files().iter().map(AsRef::as_ref).collect();
    let mut notes = Vec::new();
    if !files.contains(Path::new(FILE)) {
        notes.push(format!(
            "Git ignores {FILE}, or has it with other upper and lower case letters, so other \
             machines may use the default limits. Commit it with exactly this name."
        ));
    }
    for Entry { line, key, .. } in entries {
        if key.contains('*') {
            continue;
        }
        let problem = if matches!(repo.locate(key), Err(ReadError::Folder)) {
            format!(
                "is a folder, so its limit applies to no file. Write \"{key}/**\" to limit each file in it."
            )
        } else if !files.contains(Path::new(key)) {
            "matches no file. Correct the path, including upper and lower case, or remove the \
             line. Files that Git ignores are not checked."
                .to_owned()
        } else {
            continue;
        };
        notes.push(printable(&format!("{FILE}:{line}: \"{key}\" {problem}")));
    }
    notes
}

/// Reads the file's text into the limits that it sets.
fn parse(contents: &[u8]) -> Result<Vec<Entry>, ConfigError> {
    let contents = contents.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(contents);
    let text = std::str::from_utf8(contents).map_err(|error| ConfigError {
        line: Some(line_at(contents, error.valid_up_to())),
        message: "this line is not valid UTF-8. Save the file as UTF-8.".to_owned(),
    })?;
    let error_at = |span: Range<usize>, message: String| ConfigError {
        line: Some(line_at(contents, span.start)),
        message,
    };
    let document = DeTable::parse(text).map_err(|error| ConfigError {
        line: error.span().map(|span| line_at(contents, span.start)),
        message: format!(
            "this is not valid TOML: {}. Correct it. A limit is a line such as \
             `\"docs/plan.md\" = 5000`, with quotes and forward slashes.",
            error.message()
        ),
    })?;
    let document = document.get_ref();

    // This comes first, because a newer version may have other keys.
    let Some((key, version)) = document.get_key_value("version") else {
        let mut keys = document.keys();
        if let Some(key) = keys.find(|key| nearest_key(key.get_ref()) == Some("version")) {
            return Err(error_at(key.span(), unknown_key(key.get_ref())));
        }
        return Err(ConfigError {
            line: None,
            message: format!(
                "has no version. Add `version = {VERSION}` as its first line, above `[limits]`."
            ),
        });
    };
    match positive(version.get_ref()) {
        Ok(VERSION) => {}
        Ok(newer) => {
            return Err(error_at(
                key.span(),
                format!(
                    "version {newer} needs a newer Loadline, because this one reads only \
                     version {VERSION}. Update Loadline."
                ),
            ));
        }
        Err(actual) => {
            return Err(error_at(
                key.span(),
                format!("the version is {actual}. Write `version = {VERSION}`."),
            ));
        }
    }

    let mut entries = Vec::new();
    for (key, value) in in_order(document) {
        match key.get_ref().as_ref() {
            "version" => {}
            "limits" => {
                let DeValue::Table(limits) = value.get_ref() else {
                    return Err(error_at(
                        key.span(),
                        "`limits` must be a table. Write `[limits]` on a line of its own, and \
                         below it a line such as `\"docs/plan.md\" = 5000` for each limit."
                            .to_owned(),
                    ));
                };
                for (key, value) in in_order(limits) {
                    let is_quoted = text[key.span()].starts_with(['"', '\'']);
                    let tokens = limit(key.get_ref(), is_quoted, value.get_ref())
                        .map_err(|message| error_at(key.span(), message))?;
                    entries.push(Entry {
                        line: line_at(contents, key.span().start),
                        key: key.get_ref().to_string(),
                        tokens,
                    });
                }
            }
            unknown => return Err(error_at(key.span(), unknown_key(unknown))),
        }
    }
    Ok(entries)
}

/// The number of the line that holds this byte, counting from 1.
fn line_at(contents: &[u8], position: usize) -> usize {
    let before = contents.iter().take(position);
    before.filter(|&&byte| byte == b'\n').count() + 1
}

type Item<'t, 'i> = (
    &'t Spanned<toml::de::DeString<'i>>,
    &'t Spanned<DeValue<'i>>,
);

/// The keys of a table as they come in the file, so that the first mistake in it
/// is reported first.
fn in_order<'t, 'i>(table: &'t DeTable<'i>) -> Vec<Item<'t, 'i>> {
    let mut items: Vec<_> = table.iter().collect();
    items.sort_by_key(|(key, _)| key.span().start);
    items
}

/// Reads a limit, or explains what is wrong with it or its key.
fn limit(key: &str, is_quoted: bool, value: &DeValue) -> Result<usize, String> {
    if !is_quoted && let DeValue::Table(_) = value {
        let mut path = key.to_owned();
        let mut value = value;
        while let DeValue::Table(table) = value
            && let Some((key, inner)) = table.iter().next()
        {
            path.push('.');
            path.push_str(key.get_ref());
            value = inner.get_ref();
        }
        return Err(format!(
            "{path} is not in quotes, so TOML reads each part between dots as a table. Put the \
             whole path in quotes, directly under `[limits]`, as in `\"docs/plan.md\" = 5000`."
        ));
    }
    check_key(key)?;
    positive(value).map_err(|actual| {
        format!(
            "the limit of \"{key}\" is {actual}. It must be a whole number of tokens above zero, \
             written without quotes, such as 5000."
        )
    })
}

/// Reads a whole number above zero, or says what the value is instead.
fn positive(value: &DeValue) -> Result<usize, String> {
    let actual = match value {
        DeValue::Integer(number) => {
            return match usize::from_str_radix(number.as_str(), number.radix()) {
                Ok(positive) if positive > 0 => Ok(positive),
                Err(error) if *error.kind() == std::num::IntErrorKind::PosOverflow => {
                    Err("too large".to_owned())
                }
                _ => Err(number.to_string()),
            };
        }
        DeValue::Float(_) => "a decimal number",
        DeValue::String(_) => "text in quotes",
        DeValue::Boolean(_) => "true or false",
        DeValue::Datetime(_) => "a date or time",
        DeValue::Array(_) => "a list",
        DeValue::Table(_) => "a table",
    };
    Err(actual.to_owned())
}

fn unknown_key(unknown: &str) -> String {
    let next_step = match nearest_key(unknown) {
        Some(key) => format!("Did you mean `{key}`?"),
        None => "The only keys are `version` and `limits`, and the limit of each file goes under \
                 `[limits]`. If this file was written for a newer Loadline, update Loadline."
            .to_owned(),
    };
    format!("unknown key `{unknown}`. {next_step}")
}

/// The valid key that an unknown one was probably meant to be.
fn nearest_key(unknown: &str) -> Option<&'static str> {
    let nearest = KEYS.iter().map(|key| (distance(unknown, key), *key)).min();
    nearest
        .filter(|&(distance, _)| distance <= 2)
        .map(|(_, key)| key)
}

/// How many characters to add, remove or replace to turn one text into another.
fn distance(from: &str, to: &str) -> usize {
    let mut row: Vec<usize> = (0..=to.chars().count()).collect();
    for (above, from) in from.chars().enumerate() {
        let mut diagonal = above;
        row[0] = above + 1;
        for (left, to) in to.chars().enumerate() {
            let replaced = diagonal + usize::from(from != to);
            diagonal = row[left + 1];
            row[left + 1] = replaced.min(diagonal + 1).min(row[left] + 1);
        }
    }
    row[row.len() - 1]
}

/// Compiles a path or glob that means the same on every platform. The path
/// separator is always a forward slash, and upper and lower case differ.
fn glob(key: &str) -> Result<Glob, globset::Error> {
    // Brackets are common in file names, as in `app/[id]/page.md`.
    GlobBuilder::new(&key.replace('[', "\\["))
        .literal_separator(true)
        .backslash_escape(true)
        .build()
}

/// Finds mistakes in a path or glob that would make it match nothing, or
/// something other than it seems to.
fn check_key(key: &str) -> Result<(), String> {
    let mistake = |problem: &str| Err(format!("\"{key}\" {problem}"));
    if key.is_empty() {
        return mistake(
            "is an empty path. Write a path from the top of the repository, such as \
             \"docs/plan.md\".",
        );
    }
    if key.contains(|character: char| character == '\\' || character.is_control()) {
        return mistake(
            "has a backslash, or a control character that TOML made from one. Separate folders \
             with forward slashes on every platform.",
        );
    }
    if key.contains(['{', '}']) {
        return mistake(
            "has a brace, which is not supported. Write one line for each choice, or `*` in place \
             of a brace in a name.",
        );
    }
    if key.contains('?') {
        return mistake("has a `?`, which is not supported. Write `*` instead.");
    }
    if key.starts_with('/') {
        return mistake(
            "starts with a slash. Remove it. Every path starts from the top of the repository.",
        );
    }
    if let Some(folder) = key.strip_suffix('/') {
        return mistake(&format!(
            "ends with a slash. Write \"{folder}/**\" to limit each file in that folder."
        ));
    }
    for part in key.split('/') {
        match part {
            "" => return mistake("has two slashes in a row. Remove one."),
            "." => return mistake("has `.` as a folder. Remove the `./`."),
            ".." => {
                return mistake(
                    "has `..` as a folder. Write the path from the top of the repository. Files \
                     outside it are never read.",
                );
            }
            part if part != "**" && part.contains("**") => {
                return mistake(
                    "has `**` next to other characters. Use `**` only as a whole folder, as in \
                     \"docs/**/*.md\".",
                );
            }
            _ => {}
        }
    }
    Ok(())
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = printable(&self.message);
        match self.line {
            Some(line) => write!(f, "{FILE}:{line}: {message}"),
            None => write!(f, "{FILE} {message}"),
        }
    }
}
