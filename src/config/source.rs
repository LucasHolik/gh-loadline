//! What the files in TOML that Loadline reads have in common: how they are parsed,
//! their version, and how a mistake is reported with its line.

use std::fmt;
use std::ops::Range;

use toml::Spanned;
use toml::de::{DeTable, DeValue};

use crate::conflicts;
use crate::repo::{ReadError, Repo};
use crate::text::{nearest, printable};

/// The version of the format of both files, not of Loadline.
const VERSION: usize = 1;

/// Why one of the files cannot be used. Displays as the place, the problem and the
/// next step.
#[derive(Debug)]
pub struct ConfigError {
    file: &'static str,
    line: Option<usize>,
    message: String,
}

/// What a kind of file may have in it.
pub struct Format {
    /// Its path from the top of the repository.
    pub file: &'static str,
    /// Its main table, as in `limits`.
    pub table: &'static str,
    /// What a line in that table is, as in `A limit`.
    pub line_name: &'static str,
    /// Every key at its top, with `version`.
    pub keys: &'static [&'static str],
    /// Completes "unknown key", if it is like none of them.
    pub about_keys: &'static str,
}

/// The text of a file, with a quick way to find the line of a place.
pub struct Source<'t> {
    format: &'static Format,
    text: &'t str,
    line_ends: Vec<usize>,
}

pub type Item<'t, 'i> = (
    &'t Spanned<toml::de::DeString<'i>>,
    &'t Spanned<DeValue<'i>>,
);

/// Reads a file, if there is one.
pub fn read(repo: &Repo, format: &Format) -> Result<Option<Vec<u8>>, ConfigError> {
    match repo.read(format.file) {
        Ok(contents) => Ok(Some(contents)),
        Err(ReadError::Missing) => Ok(None),
        Err(error) => {
            let (reason, next_step) = error.explain();
            let message = format!("cannot be read: {reason}. {next_step}");
            Err(ConfigError::new(format.file, None, message))
        }
    }
}

impl<'t> Source<'t> {
    pub fn new(format: &'static Format, contents: &'t [u8]) -> Result<Self, ConfigError> {
        let text = std::str::from_utf8(contents).map_err(|error| {
            let line = line_at(contents, error.valid_up_to());
            let message = "this line is not valid UTF-8. Save the file as UTF-8.";
            ConfigError::new(format.file, Some(line), message)
        })?;
        Ok(Self {
            format,
            text,
            // Counting the lines before every key would be slow in a long file.
            line_ends: text.match_indices('\n').map(|(end, _)| end).collect(),
        })
    }

    pub fn text(&self) -> &'t str {
        self.text
    }

    /// The line that a place in the text is on, counting from 1.
    pub fn line_of(&self, span: &Range<usize>) -> usize {
        self.line_ends.partition_point(|&end| end < span.start) + 1
    }

    pub fn error_at(&self, span: &Range<usize>, message: impl Into<String>) -> ConfigError {
        ConfigError::new(self.format.file, Some(self.line_of(span)), message)
    }

    /// Whether a key has quotes around it.
    pub fn is_quoted(&self, key: &Range<usize>) -> bool {
        self.text[key.clone()].starts_with(['"', '\''])
    }

    /// Parses the text, and checks its version. That comes first, because a newer
    /// version may have other keys.
    pub fn parse(&self) -> Result<DeTable<'t>, ConfigError> {
        let Format {
            file,
            table,
            line_name,
            ..
        } = self.format;
        let contents = self.text.as_bytes();
        let document = DeTable::parse(self.text).map_err(|error| {
            if let Some(line) = self.text.lines().position(conflicts::is_mark) {
                let message = format!("this is a merge conflict. {}", conflicts::NEXT_STEP);
                return ConfigError::new(file, Some(line + 1), message);
            }
            let start = error.span().map(|span| span.start);
            let next_step = if start.is_some_and(|start| is_separator(contents, start)) {
                "Write a number with digits only, such as `5000` or `5_000`, not `5,000`."
                    .to_owned()
            } else {
                format!(
                    "Correct it. {line_name} is a line such as `\"docs/plan.md\" = 5000`, with \
                     quotes and forward slashes."
                )
            };
            let line = start.map(|start| line_at(contents, start));
            let message = format!("this is not valid TOML: {}. {next_step}", error.message());
            ConfigError::new(file, line, message)
        })?;
        let document = document.into_inner();
        let Some((key, version)) = document.get_key_value("version") else {
            let mut keys = document.keys();
            if let Some(key) = keys.find(|key| self.nearest_key(key.get_ref()) == Some("version")) {
                return Err(self.unknown_key(key));
            }
            let message = format!(
                "has no version. Add `version = {VERSION}` as its first line, above `[{table}]`."
            );
            return Err(ConfigError::new(file, None, message));
        };
        let message = match positive(version.get_ref()) {
            Ok(VERSION) => return Ok(document),
            Ok(newer) => format!(
                "version {newer} needs a newer Loadline, because this one reads only version \
                 {VERSION}. Update Loadline."
            ),
            Err(actual) => format!("the version is {actual}. Write `version = {VERSION}`."),
        };
        Err(self.error_at(&key.span(), message))
    }

    pub fn unknown_key(&self, key: &Spanned<toml::de::DeString>) -> ConfigError {
        let unknown = key.get_ref();
        let next_step = match self.nearest_key(unknown) {
            Some(key) => format!("Did you mean `{key}`?"),
            None => format!(
                "{} If this file was written for a newer Loadline, update Loadline.",
                self.format.about_keys
            ),
        };
        self.error_at(&key.span(), format!("unknown key `{unknown}`. {next_step}"))
    }

    /// The valid key that an unknown one was probably meant to be.
    fn nearest_key(&self, unknown: &str) -> Option<&'static str> {
        nearest(unknown, self.format.keys.iter().copied())
    }
}

/// Whether this byte is a comma between digits, as in `5,000`.
fn is_separator(contents: &[u8], position: usize) -> bool {
    let is_digit = |byte: Option<&u8>| byte.is_some_and(u8::is_ascii_digit);
    contents.get(position) == Some(&b',')
        && is_digit(contents[..position].last())
        && is_digit(contents.get(position + 1))
}

/// The number of the line that holds this byte, counting from 1.
fn line_at(contents: &[u8], position: usize) -> usize {
    let before = contents.iter().take(position);
    before.filter(|&&byte| byte == b'\n').count() + 1
}

/// The keys of a table as they come in the file, so that the first mistake in it
/// is reported first.
pub fn in_order<'t, 'i>(table: &'t DeTable<'i>) -> Vec<Item<'t, 'i>> {
    let mut items: Vec<_> = table.iter().collect();
    items.sort_by_key(|(key, _)| key.span().start);
    items
}

/// Reads a whole number above zero, or says what the value is instead.
pub fn positive(value: &DeValue) -> Result<usize, String> {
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

/// Explains why a path without quotes has a table instead of a number. Nothing if
/// it has something else.
pub fn explain_unquoted(key: &str, value: &DeValue, table: &str) -> Option<String> {
    let DeValue::Table(_) = value else {
        return None;
    };
    let mut path = key.to_owned();
    let mut value = value;
    while let DeValue::Table(table) = value
        && let Some((key, inner)) = table.iter().next()
    {
        path.push('.');
        path.push_str(key.get_ref());
        value = inner.get_ref();
    }
    Some(format!(
        "{path} is not in quotes, so TOML reads each part between dots as a table. Put the whole \
         path in quotes, directly under `[{table}]`, as in `\"docs/plan.md\" = 5000`."
    ))
}

impl ConfigError {
    pub fn new(file: &'static str, line: Option<usize>, message: impl Into<String>) -> Self {
        Self {
            file,
            line,
            message: message.into(),
        }
    }

    /// The path of the file that has the mistake, from the top of the repository.
    pub fn file(&self) -> &'static str {
        self.file
    }

    /// The line of the file that has the mistake, if it is on one.
    pub fn line(&self) -> Option<usize> {
        self.line
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (file, message) = (self.file, printable(&self.message));
        match self.line {
            Some(line) => write!(f, "{file}:{line}: {message}"),
            None => write!(f, "{file} {message}"),
        }
    }
}
