//! Reads `loadline.toml` from the top of the repository, decides which limit
//! applies to a file, and holds the types of records.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::ops::Range;
use std::path::Path;

use globset::{Glob, GlobBuilder, GlobSet};
use toml::Spanned;
use toml::de::{DeTable, DeValue};

use crate::entry;
use crate::findings::{Finding, Kind as FindingKind};
use crate::repo::{FilePath, ReadError, Repo};
use crate::text::{excerpt, nearest, printable};

/// The path of the config from the top of the repository.
pub const FILE: &str = "loadline.toml";
/// The version of the file's format, not of Loadline.
const VERSION: usize = 1;
const KEYS: [&str; 3] = ["version", "limits", "records"];
/// The limit in tokens for each entry file, unless the config sets another.
const DEFAULT_LIMIT: usize = 4_000;
/// The limit in tokens for each record, unless the config sets another.
const DEFAULT_RECORD_LIMIT: usize = 1_500;

/// The settings of a repository: its own from `loadline.toml`, and the defaults.
pub struct Config {
    /// For each listed file that has one.
    limits: HashMap<FilePath, Limit>,
    records: RecordRules,
    findings: Vec<Finding>,
    has_file: bool,
}

/// The `[records]` table, or what stands in for it.
struct RecordRules {
    types: Vec<RecordType>,
    /// Nothing without the table.
    limit: Option<usize>,
}

/// A type of record, such as a decision.
#[derive(Clone)]
pub struct RecordType {
    pub name: String,
    /// What its IDs start with, before the hyphen.
    pub prefix: String,
    /// The path from the top, with forward slashes. Each type has its own.
    pub folder: String,
    /// Every status that it can have, in the order of the groups.
    pub statuses: Vec<(Group, String)>,
}

/// What a status says about a record.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Group {
    /// Still to be dealt with.
    Open,
    /// Settled, and still true.
    Active,
    /// No longer true or of use.
    Retired,
}

/// The limit that applies to a file.
#[derive(Clone, Copy)]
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

/// What the file sets.
#[derive(Default)]
struct Settings {
    limits: Vec<Entry>,
    records: Option<RecordRules>,
    folders: Vec<Folder>,
}

/// A folder that the file chooses for a type of record.
struct Folder {
    line: usize,
    path: String,
    record_type: String,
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
        let settings = match repo.read(FILE) {
            Ok(contents) => Some(parse(&contents)?),
            Err(ReadError::Missing) => None,
            Err(error) => {
                let (reason, next_step) = error.explain();
                return Err(ConfigError {
                    line: None,
                    message: format!("cannot be read: {reason}. {next_step}"),
                });
            }
        };
        let has_file = settings.is_some();
        let settings = settings.unwrap_or_default();
        let (limits, matched) = apply(repo, &settings.limits)?;
        let findings = if has_file {
            review(repo, &settings, &matched)
        } else {
            Vec::new()
        };
        Ok(Self {
            limits,
            records: settings.records.unwrap_or_else(|| RecordRules {
                types: default_types(),
                limit: None,
            }),
            findings,
            has_file,
        })
    }

    /// The limit that applies to a listed file, if any. The most specific key
    /// wins.
    pub fn limit_for(&self, path: &FilePath) -> Option<Limit> {
        self.limits.get(path).copied()
    }

    /// The types that records can have. No two have the same prefix or folder.
    pub fn record_types(&self) -> &[RecordType] {
        &self.records.types
    }

    /// The limit in tokens for a record that no key matches, or nothing if the
    /// repository has not asked for its records to be checked (D-027).
    pub fn record_limit(&self) -> Option<usize> {
        self.records.limit
    }

    /// Settings that may not do what their author meant.
    pub fn findings(&self) -> &[Finding] {
        &self.findings
    }

    /// Whether the repository has a config, rather than only the defaults.
    pub fn has_file(&self) -> bool {
        self.has_file
    }
}

impl Group {
    const ALL: [Self; 3] = [Self::Open, Self::Active, Self::Retired];

    /// The key that lists its statuses.
    fn key(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Active => "active",
            Self::Retired => "retired",
        }
    }
}

impl RecordType {
    /// The group of a status, or nothing if the type does not have it.
    pub fn group_of(&self, status: &str) -> Option<Group> {
        let found = self.statuses.iter().find(|(_, own)| own == status);
        found.map(|&(group, _)| group)
    }

    /// Replaces the statuses of one group.
    fn set_statuses(&mut self, group: Group, statuses: Vec<String>) {
        self.statuses.retain(|&(other, _)| other != group);
        let statuses = statuses.into_iter().map(|status| (group, status));
        self.statuses.extend(statuses);
        self.statuses.sort_by_key(|&(group, _)| group);
    }
}

/// The types of a repository that sets none.
pub fn default_types() -> Vec<RecordType> {
    use Group::{Active, Open, Retired};
    let new = |name: &str, prefix: &str, folder: &str, statuses: &[(Group, &str)]| RecordType {
        name: name.to_owned(),
        prefix: prefix.to_owned(),
        folder: folder.to_owned(),
        statuses: statuses
            .iter()
            .map(|&(group, status)| (group, status.to_owned()))
            .collect(),
    };
    vec![
        new(
            "decision",
            "D",
            "docs/decisions",
            &[
                (Open, "open"),
                (Active, "accepted"),
                (Retired, "superseded"),
                (Retired, "withdrawn"),
            ],
        ),
        new(
            "bug",
            "B",
            "docs/bugs",
            &[(Open, "open"), (Retired, "fixed"), (Retired, "wontfix")],
        ),
        new(
            "edge-case",
            "E",
            "docs/edge-cases",
            &[(Open, "open"), (Active, "handled"), (Retired, "withdrawn")],
        ),
    ]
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

/// Finds the limit of each listed file, and which entries match any file, by
/// their position. One pass gives both, because matching is the slow part.
fn apply(
    repo: &Repo,
    entries: &[Entry],
) -> Result<(HashMap<FilePath, Limit>, HashSet<usize>), ConfigError> {
    let in_any_folder = entry::NAMES.map(|name| format!("**/{name}"));
    let defaults = in_any_folder
        .iter()
        .map(String::as_str)
        .chain([entry::COPILOT_FILE])
        .map(|key| (key, DEFAULT_LIMIT, false));
    let own = entries
        .iter()
        .map(|entry| (entry.key.as_str(), entry.tokens, true));
    let (globs, rules): (Vec<_>, Vec<_>) = own
        .chain(defaults)
        .map(|(key, tokens, is_from_user)| (glob(key), Rule::new(key, tokens, is_from_user)))
        .unzip();
    let globs: Result<Vec<_>, _> = globs.into_iter().collect();
    let keys = globs.and_then(GlobSet::new).map_err(|error| ConfigError {
        line: None,
        message: format!(
            "has globs that cannot be used together: {}. Use fewer or shorter ones.",
            error.kind()
        ),
    })?;

    let mut limits = HashMap::new();
    let mut matched = HashSet::new();
    for path in repo.files() {
        let matches = keys.matches(path);
        if let Some(rule) = matches.iter().map(|&index| rules[index]).max() {
            let limit = Limit {
                tokens: rule.tokens.0,
                is_exact: rule.kind == Kind::Path,
            };
            limits.insert(path.clone(), limit);
        }
        matched.extend(matches);
    }
    Ok((limits, matched))
}

/// Finds settings that may not do what their author meant.
fn review(repo: &Repo, settings: &Settings, matched: &HashSet<usize>) -> Vec<Finding> {
    let files: HashSet<&Path> = repo.files().iter().map(AsRef::as_ref).collect();
    let folders: HashSet<&Path> = files
        .iter()
        .flat_map(|file| file.ancestors().skip(1))
        .collect();
    let mut findings = Vec::new();
    if !files.contains(Path::new(FILE)) {
        let message = format!(
            "Git ignores {FILE}, or has it with other upper and lower case letters, so other \
             machines may use the default limits."
        );
        let next_step = "Commit it with exactly this name.";
        findings.push(Finding::new(FindingKind::ConfigIgnored, message, next_step).in_file(FILE));
    }
    for (index, Entry { line, key, .. }) in settings.limits.iter().enumerate() {
        let is_glob = key.contains('*');
        // Git lists a symlink to a folder as a file, so this comes first.
        let (kind, problem, next_step) = if !is_glob
            && matches!(repo.locate(key), Err(ReadError::Folder))
        {
            if folders.contains(Path::new(key)) {
                (
                    FindingKind::LimitOnFolder,
                    "is a folder, so its limit applies to no file.",
                    format!("Write \"{key}/**\" to limit each file in it."),
                )
            } else {
                (
                    FindingKind::LimitOnFolder,
                    "is a folder, and Loadline checks no file under that path.",
                    "Correct any upper and lower case. If it is a symlink, write the path that it \
                     leads to. If it is a submodule, put the limit in a loadline.toml inside it. \
                     Otherwise, remove the line."
                        .to_owned(),
                )
            }
        } else if matched.contains(&index) {
            continue;
        } else {
            let next_step = if is_glob {
                "Correct it, including upper and lower case, or remove the line. `*` stays within \
                 one file or folder name, and `**` is any number of folders. Files that Git \
                 ignores, and those in submodules or symlinked folders, are not checked."
            } else {
                "Correct the path, including upper and lower case, or remove the line. Files that \
                 Git ignores, and those in submodules or symlinked folders, are not checked."
            };
            (
                FindingKind::LimitMatchesNothing,
                "matches no file.",
                next_step.to_owned(),
            )
        };
        let message = printable(&format!("{FILE}:{line}: \"{key}\" {problem}"));
        let finding = Finding::new(kind, message, printable(&next_step));
        findings.push(finding.in_file(FILE).on_line(*line));
    }
    // Only a note, because a new repository may have no records yet.
    for folder in &settings.folders {
        if folders.contains(Path::new(&folder.path)) {
            continue;
        }
        let message = format!(
            "{FILE}:{}: no file that Loadline checks is in \"{}\", the folder for records of the \
             type `{}`.",
            folder.line, folder.path, folder.record_type
        );
        let next_step = "If there should be records in it, correct the path, including upper and \
                         lower case. Files that Git ignores, and those in submodules or symlinked \
                         folders, are not checked.";
        let finding = Finding::new(
            FindingKind::RecordFolderEmpty,
            printable(&message),
            next_step,
        );
        findings.push(finding.in_file(FILE).on_line(folder.line));
    }
    findings
}

/// Reads the file's text into what it sets.
fn parse(contents: &[u8]) -> Result<Settings, ConfigError> {
    let text = std::str::from_utf8(contents).map_err(|error| ConfigError {
        line: Some(line_at(contents, error.valid_up_to())),
        message: "this line is not valid UTF-8. Save the file as UTF-8.".to_owned(),
    })?;
    // Counting the lines before every key would be slow in a long file.
    let line_ends: Vec<usize> = text.match_indices('\n').map(|(end, _)| end).collect();
    let line_of = |span: Range<usize>| line_ends.partition_point(|&end| end < span.start) + 1;
    let error_at = |span: Range<usize>, message: String| ConfigError {
        line: Some(line_of(span)),
        message,
    };
    let document = DeTable::parse(text).map_err(|error| {
        let start = error.span().map(|span| span.start);
        let next_step = if start.is_some_and(|start| is_separator(contents, start)) {
            "Write a number with digits only, such as `5000` or `5_000`, not `5,000`."
        } else {
            "Correct it. A limit is a line such as `\"docs/plan.md\" = 5000`, with quotes and \
             forward slashes."
        };
        ConfigError {
            line: start.map(|start| line_at(contents, start)),
            message: format!("this is not valid TOML: {}. {next_step}", error.message()),
        }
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
    let mut rules = None;
    let mut folders = Vec::new();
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
                        line: line_of(key.span()),
                        key: key.get_ref().to_string(),
                        tokens,
                    });
                }
            }
            "records" => {
                let DeValue::Table(table) = value.get_ref() else {
                    return Err(error_at(
                        key.span(),
                        "`records` must be a table. Write `[records]` on a line of its own, and \
                         below it any settings, such as `limit = 1500`."
                            .to_owned(),
                    ));
                };
                let found = record_rules(table).map_err(|(span, message)| error_at(span, message));
                let (found, places) = found?;
                folders.extend(places.into_iter().map(|(index, place)| Folder {
                    line: line_of(place),
                    path: found.types[index].folder.clone(),
                    record_type: found.types[index].name.clone(),
                }));
                rules = Some(found);
            }
            unknown => return Err(error_at(key.span(), unknown_key(unknown))),
        }
    }
    Ok(Settings {
        limits: entries,
        records: rules,
        folders,
    })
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
        let hint = if let DeValue::Table(_) = value {
            " To limit a file in a folder, write its full path as one key, directly under \
             `[limits]`, as in `\"docs/plan.md\" = 5000`."
        } else {
            ""
        };
        format!(
            "the limit of \"{key}\" is {actual}. It must be a whole number of tokens above zero, \
             written without quotes, such as 5000.{hint}"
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
        None => "The only keys are `version`, `limits` and `records`, and the limit of each file \
                 goes under `[limits]`. If this file was written for a newer Loadline, update Loadline."
            .to_owned(),
    };
    format!("unknown key `{unknown}`. {next_step}")
}

/// The valid key that an unknown one was probably meant to be.
fn nearest_key(unknown: &str) -> Option<&'static str> {
    nearest(unknown, KEYS)
}

/// A mistake in the `[records]` table, with its place in the file.
type Misplaced = (Range<usize>, String);
/// The position of a type of record, with a place in the file.
type TypePlace = (usize, Range<usize>);

/// Reads the `[records]` table. A default type keeps what the table leaves out.
/// Also gives each type with a folder that is not a default, by its position, and
/// the place of that setting.
fn record_rules(table: &DeTable) -> Result<(RecordRules, Vec<TypePlace>), Misplaced> {
    let mut limit = DEFAULT_RECORD_LIMIT;
    let mut types = default_types();
    let defaults: HashMap<_, _> = default_types()
        .into_iter()
        .enumerate()
        .map(|(index, own)| (own.name, index))
        .collect();
    let mut folders = Vec::new();
    // The types that the table has, by their positions, with their places.
    let mut given = Vec::new();
    for (key, value) in in_order(table) {
        let name = key.get_ref().as_ref();
        let error = |message: String| (key.span(), message);
        if name == "limit" {
            limit = positive(value.get_ref()).map_err(|actual| {
                error(format!(
                    "the limit of records is {actual}. It must be a whole number of tokens above \
                     zero, written without quotes, such as {DEFAULT_RECORD_LIMIT}."
                ))
            })?;
            continue;
        }
        let DeValue::Table(settings) = value.get_ref() else {
            let next_step = match nearest(name, ["limit"]) {
                Some(key) => format!("Did you mean `{key}`?"),
                None => "The only key is `limit`, and each type of record has a table of its own, \
                         such as `[records.decision]`."
                    .to_owned(),
            };
            return Err(error(format!(
                "unknown key `{name}` in `[records]`. {next_step}"
            )));
        };
        let is_name = |name: &str| {
            name.starts_with(|first: char| first.is_ascii_alphabetic())
                && name
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric() || "-_".contains(character))
        };
        if !is_name(name) {
            return Err(error(format!(
                "`{name}` cannot be the name of a type of record. Use only letters from a to z, \
                 digits, `-` and `_`, and start with a letter."
            )));
        }
        // No name comes twice in valid TOML, so only a default can be known.
        let known = defaults.get(name).copied();
        let mut changed = known.map_or_else(
            || RecordType {
                name: name.to_owned(),
                prefix: String::new(),
                folder: String::new(),
                statuses: Vec::new(),
            },
            |index| types[index].clone(),
        );
        let folder_place = change_type(&mut changed, settings)?;
        if changed.prefix.is_empty() || changed.folder.is_empty() {
            let known = types.iter().map(|known| known.name.as_str());
            let next_step = match nearest(name, known) {
                Some(known) => format!("Did you mean `{known}`?"),
                None => format!(
                    "Add both below `[records.{name}]`, such as `prefix = \"R\"` and `folder = \
                     \"docs/{name}\"`."
                ),
            };
            return Err(error(format!(
                "`{name}` is a new type of record, so it needs a `prefix` and a `folder`. \
                 {next_step}"
            )));
        }
        if changed.statuses.is_empty() {
            return Err(error(format!(
                "the type `{name}` has no status. Add at least one, such as `open = [\"open\"]`."
            )));
        }
        let index = known.unwrap_or(types.len());
        given.push((index, key.span()));
        let is_default = known.is_some_and(|index| types[index].folder == changed.folder);
        folders.extend(
            folder_place
                .filter(|_| !is_default)
                .map(|place| (index, place)),
        );
        match known {
            Some(index) => types[index] = changed,
            None => types.push(changed),
        }
    }
    check_shared(&types, &given)?;
    let limit = Some(limit);
    Ok((RecordRules { types, limit }, folders))
}

/// Finds two types with one prefix or one folder. This comes after reading every
/// type, because two of them may swap theirs. Two that the table has are reported
/// at the second.
fn check_shared(types: &[RecordType], given: &[TypePlace]) -> Result<(), Misplaced> {
    let places: HashMap<_, _> = given.iter().cloned().collect();
    let untouched = (0..types.len()).filter(|index| !places.contains_key(index));
    let mut by_prefix = HashMap::new();
    let mut by_folder = HashMap::new();
    for index in untouched.chain(given.iter().map(|&(index, _)| index)) {
        let own = &types[index];
        let (same, other) = if let Some(other) = by_prefix.insert(&own.prefix, own) {
            (format!("prefix `{}`", own.prefix), other)
        } else if let Some(other) = by_folder.insert(&own.folder, own) {
            (format!("folder \"{}\"", own.folder), other)
        } else {
            continue;
        };
        // No two defaults share anything, so this one is in the table.
        let place = places.get(&index).cloned().unwrap_or_default();
        let message = format!(
            "the types `{}` and `{}` both have the {same}. Change one of them, below \
             `[records.{}]` or `[records.{}]`.",
            own.name, other.name, own.name, other.name
        );
        return Err((place, message));
    }
    Ok(())
}

/// Reads the table of one type into it, and gives the place of its folder, if it
/// has one.
fn change_type(
    record_type: &mut RecordType,
    settings: &DeTable,
) -> Result<Option<Range<usize>>, Misplaced> {
    const KEYS: [&str; 5] = ["prefix", "folder", "open", "active", "retired"];
    let mut folder_place = None;
    let mut last = None;
    for (key, value) in in_order(settings) {
        let name = key.get_ref().as_ref();
        let error = |message: String| (key.span(), message);
        let text = match value.get_ref() {
            DeValue::String(text) => Some(text.as_ref()),
            _ => None,
        };
        if let Some(group) = Group::ALL.into_iter().find(|group| group.key() == name) {
            let statuses = statuses(name, value.get_ref()).map_err(error)?;
            record_type.set_statuses(group, statuses);
            last = Some(key.span());
        } else if name == "prefix" {
            let is_prefix = |text: &&str| {
                text.starts_with(|first: char| first.is_ascii_alphabetic())
                    && text.chars().all(|letter| letter.is_ascii_alphanumeric())
            };
            let prefix = text.filter(is_prefix).ok_or_else(|| {
                error(
                    "`prefix` must be letters from A to Z, in either case, and digits in quotes, starting with a \
                     letter, without the hyphen, such as `prefix = \"D\"`."
                        .to_owned(),
                )
            })?;
            prefix.clone_into(&mut record_type.prefix);
        } else if name == "folder" {
            let folder = text.ok_or_else(|| {
                error(
                    "`folder` must be a path in quotes, such as `folder = \"docs/decisions\"`."
                        .to_owned(),
                )
            })?;
            check_folder(folder).map_err(error)?;
            folder.clone_into(&mut record_type.folder);
            folder_place = Some(key.span());
        } else {
            let next_step = match nearest(name, KEYS) {
                Some(key) => format!("Did you mean `{key}`?"),
                None => "The only keys are `prefix`, `folder`, `open`, `active` and `retired`."
                    .to_owned(),
            };
            return Err(error(format!(
                "unknown key `{name}` for the type `{}`. {next_step}",
                record_type.name
            )));
        }
    }
    let mut known = HashSet::new();
    let repeated = record_type
        .statuses
        .iter()
        .find(|(_, status)| !known.insert(status));
    if let (Some((_, status)), Some(place)) = (repeated, &last) {
        let groups = record_type.statuses.iter().filter(|(_, own)| own == status);
        let mut keys: Vec<_> = groups
            .map(|(group, _)| format!("`{}`", group.key()))
            .collect();
        keys.dedup();
        let message = format!(
            "the status `{status}` of the type `{}` is given more than once, in {}. Keep it in \
             one of `open`, `active` and `retired`. A default type keeps the statuses of each \
             that you leave out.",
            record_type.name,
            keys.join(" and ")
        );
        return Err((place.clone(), message));
    }
    Ok(folder_place)
}

/// Reads the list of statuses at a key, or explains what is wrong with it.
fn statuses(key: &str, value: &DeValue) -> Result<Vec<String>, String> {
    let no_list = || {
        format!(
            "`{key}` must be a list of statuses, each in quotes, such as `{key} = [\"{key}\"]`."
        )
    };
    let DeValue::Array(items) = value else {
        return Err(no_list());
    };
    let status = |item: &Spanned<DeValue>| match item.get_ref() {
        DeValue::String(text) if text.trim().is_empty() => Err(no_list()),
        DeValue::String(text) if text.trim() != text.as_ref() => Err(format!(
            "`{key}` has the status \"{}\", which starts or ends with a space, so no record would \
             match it. Remove the space.",
            excerpt(text)
        )),
        DeValue::String(text) => Ok(text.to_string()),
        _ => Err(no_list()),
    };
    items.iter().map(status).collect()
}

/// Finds mistakes in the path of a folder that would make it match no file.
fn check_folder(folder: &str) -> Result<(), String> {
    let mistake = |problem: &str| Err(format!("\"{folder}\" {problem}"));
    if folder.is_empty() {
        return mistake(
            "is an empty path. Write a path from the top of the repository, such as \
             \"docs/decisions\".",
        );
    }
    if folder.contains(['*', '?', '{', '}']) {
        return mistake(
            "has a `*`, `?` or brace. The records of a type are in one folder and those below it, \
             so write its path without wildcards.",
        );
    }
    if folder.ends_with('/') && !folder.starts_with('/') {
        return mistake("ends with a slash. Remove it.");
    }
    check_key(folder)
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

impl ConfigError {
    /// The line of `FILE` that has the mistake, if it is on one.
    pub fn line(&self) -> Option<usize> {
        self.line
    }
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
