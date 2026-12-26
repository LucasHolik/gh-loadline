//! Reads `loadline.toml` from the top of the repository, decides which limit
//! applies to a file, and holds the types of records and the baseline.

mod baseline;
mod ignored;
mod source;

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::Path;
use std::rc::Rc;

use toml::Spanned;
use toml::de::{DeTable, DeValue};

use crate::entry;
use crate::findings::{Finding, Kind};
use crate::patterns::{self, Patterns};
use crate::repo::{FilePath, ReadError, Repo};
use crate::text::{excerpt, nearest, printable};
use source::{Format, Source, explain_unquoted, in_order, positive};

pub use baseline::{Baseline, Entry as BaselineEntry, FILE as BASELINE_FILE, Growth, line_for};
pub use ignored::{IgnoredIds, KEY as IGNORE_KEY};
pub use source::ConfigError;

/// The path of the config from the top of the repository.
pub const FILE: &str = "loadline.toml";
const FORMAT: Format = Format {
    file: FILE,
    table: "limits",
    line_name: "A limit",
    keys: &["version", "limits", "records"],
    about_keys: "The only keys are `version`, `limits` and `records`, and the limit of each file \
                 goes under `[limits]`, and `ignore_ids_in` under `[records]`.",
};
/// The limit in tokens for each entry file, unless the config sets another.
const DEFAULT_LIMIT: usize = 4_000;
/// The limit in tokens for each record, unless the config sets another.
pub const DEFAULT_RECORD_LIMIT: usize = 1_500;

/// The settings of a repository: its own from `loadline.toml`, and the defaults.
pub struct Config {
    /// For each listed file that has one.
    limits: HashMap<FilePath, Limit>,
    rules: Rules,
    records: RecordRules,
    baseline: Option<Baseline>,
    findings: Vec<Finding>,
    has_file: bool,
}

/// Every limit that the config sets and every default, by their positions.
struct Rules {
    keys: Patterns,
    /// Whether the user set it, and its tokens. Between equally specific ones, that of
    /// the user wins, then the lower.
    limits: Vec<(bool, Reverse<usize>)>,
}

/// The `[records]` table, or what stands in for it.
struct RecordRules {
    types: Vec<RecordType>,
    /// Nothing without the table.
    limit: Option<usize>,
    ignored: Rc<IgnoredIds>,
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

/// The text of a new config with only the defaults, and with a `[records]` table or not.
pub fn new_file(with_records: bool) -> String {
    let mut text = format!(
        "\
# Settings of Loadline, which keeps the documents that AI agents rely on small, linked and
# current. Sizes are in estimated tokens. If a file outgrows its limit, shorten the file
# rather than raise the limit.
version = 1

# Every AGENTS.md, CLAUDE.md and GEMINI.md has a limit of {DEFAULT_LIMIT}, with what it imports. To set
# others, add lines like these:
#
# [limits]
# \"docs/plan.md\" = 5000
"
    );
    if with_records {
        text.push_str(&format!(
            "
# With this table, `loadline check` looks at every record of a decision, bug or edge case,
# and at citations and links. A record may have {DEFAULT_RECORD_LIMIT} tokens, unless `limit` says otherwise.
[records]
"
        ));
    }
    text
}

impl Config {
    /// Reads the config, or gives the defaults if there is none.
    pub fn load(repo: &Repo) -> Result<Self, ConfigError> {
        let settings = match source::read(repo, &FORMAT)? {
            Some(contents) => Some(parse(&contents)?),
            None => None,
        };
        let baseline = Baseline::load(repo)?;
        let has_file = settings.is_some();
        let settings = settings.unwrap_or_default();
        let rules = Rules::new(&settings.limits)?;
        let (limits, matched) = rules.apply(repo);
        let mut findings = if has_file {
            review(repo, &settings, &matched)
        } else {
            Vec::new()
        };
        findings.extend(baseline.as_ref().and_then(|own| own.explain_ignored(repo)));
        Ok(Self {
            limits,
            rules,
            records: settings.records.unwrap_or_else(|| RecordRules {
                types: default_types(),
                limit: None,
                ignored: Rc::default(),
            }),
            baseline,
            findings,
            has_file,
        })
    }

    /// The limit that applies to a listed file, if any. The most specific key
    /// wins.
    pub fn limit_for(&self, path: &FilePath) -> Option<Limit> {
        self.limits.get(path).copied()
    }

    /// The limit that would apply to a file that does not exist yet.
    pub fn limit_for_new(&self, path: &FilePath) -> Option<Limit> {
        self.rules.limit_for(path).0
    }

    /// The files that were over their limits before anyone checked them, if the
    /// repository has a list of them.
    pub fn baseline(&self) -> Option<&Baseline> {
        self.baseline.as_ref()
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

    /// The files whose IDs are only examples.
    pub fn ignored_ids(&self) -> &Rc<IgnoredIds> {
        &self.records.ignored
    }

    /// The same settings, but with a `[records]` table, if there is none.
    pub fn with_records_checked(mut self) -> Self {
        self.records.limit.get_or_insert(DEFAULT_RECORD_LIMIT);
        self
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
    pub const ALL: [Self; 3] = [Self::Open, Self::Active, Self::Retired];

    /// The key that lists its statuses. JSON uses the same names.
    pub fn key(self) -> &'static str {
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
            &[
                (Open, "open"),
                (Active, "handled"),
                (Active, "accepted"), // Known, and will stay as it is.
                (Retired, "withdrawn"),
            ],
        ),
    ]
}

impl Rules {
    fn new(entries: &[Entry]) -> Result<Self, ConfigError> {
        let in_any_folder = entry::NAMES.map(|name| format!("**/{name}"));
        let defaults = in_any_folder
            .iter()
            .map(String::as_str)
            .chain([entry::COPILOT_FILE])
            .map(|key| (key, DEFAULT_LIMIT, false));
        let own = entries
            .iter()
            .map(|entry| (entry.key.as_str(), entry.tokens, true));
        let (keys, limits): (Vec<_>, Vec<_>) = own
            .chain(defaults)
            .map(|(key, tokens, is_from_user)| (key, (is_from_user, Reverse(tokens))))
            .unzip();
        let keys = Patterns::new(keys).map_err(|problem| {
            let message = format!("has globs that cannot be used: {problem}. Use shorter ones.");
            ConfigError::new(FILE, None, message)
        })?;
        Ok(Self { keys, limits })
    }

    /// The limit for a file, and the positions of all entries that match it.
    fn limit_for(&self, path: &FilePath) -> (Option<Limit>, impl Iterator<Item = usize> + use<>) {
        let matches = self.keys.matching(path);
        // The baseline grows with the repository, and no agent has to read it.
        let is_baseline = path.as_ref() == Path::new(BASELINE_FILE);
        let rules = matches
            .iter()
            .map(|&(index, own)| (own, self.limits[index]));
        let rules = rules.filter(|(own, _)| !is_baseline || own.is_exact());
        let limit = rules
            .max()
            .map(|(specificity, (_, Reverse(tokens)))| Limit {
                tokens,
                is_exact: specificity.is_exact(),
            });
        (limit, matches.into_iter().map(|(index, _)| index))
    }

    /// Finds the limit of each listed file, and which entries match any file, by their
    /// position. One pass gives both, because matching is the slow part.
    fn apply(&self, repo: &Repo) -> (HashMap<FilePath, Limit>, HashSet<usize>) {
        let mut limits = HashMap::new();
        let mut matched = HashSet::new();
        for path in repo.files() {
            let (limit, matches) = self.limit_for(path);
            limits.extend(limit.map(|limit| (path.clone(), limit)));
            matched.extend(matches);
        }
        // These are there on other machines, so an entry for one of them has its use.
        for path in repo.left_out() {
            matched.extend(self.limit_for(path).1);
        }
        (limits, matched)
    }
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
        findings.push(Finding::new(Kind::ConfigIgnored, message, next_step).in_file(FILE));
    }
    for (index, Entry { line, key, .. }) in settings.limits.iter().enumerate() {
        let is_glob = patterns::is_glob(key);
        // Git lists a symlink to a folder as a file, so this comes first.
        let (kind, problem, next_step) = if !is_glob
            && matches!(repo.locate(key), Err(ReadError::Folder))
        {
            if folders.contains(Path::new(key)) {
                (
                    Kind::LimitOnFolder,
                    "is a folder, so its limit applies to no file.",
                    format!("Write \"{key}/**\" to limit each file in it."),
                )
            } else {
                (
                    Kind::LimitOnFolder,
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
                Kind::LimitMatchesNothing,
                "matches no file.",
                next_step.to_owned(),
            )
        };
        let message = printable(&format!("{FILE}:{line}: \"{key}\" {problem}"));
        let finding = Finding::new(kind, message, printable(&next_step));
        findings.push(finding.in_file(FILE).on_line(*line));
    }
    if let Some(records) = &settings.records {
        findings.extend(records.ignored.review(repo, &folders));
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
        let finding = Finding::new(Kind::RecordFolderEmpty, printable(&message), next_step);
        findings.push(finding.in_file(FILE).on_line(folder.line));
    }
    findings
}

/// Reads the file's text into what it sets.
fn parse(contents: &[u8]) -> Result<Settings, ConfigError> {
    let source = Source::new(&FORMAT, contents)?;
    let document = source.parse()?;

    let mut entries = Vec::new();
    let mut rules = None;
    let mut folders = Vec::new();
    for (key, value) in in_order(&document) {
        match key.get_ref().as_ref() {
            "version" => {}
            "limits" => {
                let DeValue::Table(limits) = value.get_ref() else {
                    return Err(source.error_at(
                        &key.span(),
                        "`limits` must be a table. Write `[limits]` on a line of its own, and \
                         below it a line such as `\"docs/plan.md\" = 5000` for each limit.",
                    ));
                };
                for (key, value) in in_order(limits) {
                    let is_quoted = source.is_quoted(&key.span());
                    let tokens = limit(key.get_ref(), is_quoted, value.get_ref())
                        .map_err(|message| source.error_at(&key.span(), message))?;
                    entries.push(Entry {
                        line: source.line_of(&key.span()),
                        key: key.get_ref().to_string(),
                        tokens,
                    });
                }
            }
            "records" => {
                let DeValue::Table(table) = value.get_ref() else {
                    return Err(source.error_at(
                        &key.span(),
                        "`records` must be a table. Write `[records]` on a line of its own, and \
                         below it any settings, such as `limit = 1500`.",
                    ));
                };
                let found = record_rules(table, &source);
                let (found, places) =
                    found.map_err(|(span, message)| source.error_at(&span, message))?;
                folders.extend(places.into_iter().map(|(index, place)| Folder {
                    line: source.line_of(&place),
                    path: found.types[index].folder.clone(),
                    record_type: found.types[index].name.clone(),
                }));
                rules = Some(found);
            }
            _ => return Err(source.unknown_key(key)),
        }
    }
    Ok(Settings {
        limits: entries,
        records: rules,
        folders,
    })
}

/// Reads a limit, or explains what is wrong with it or its key.
fn limit(key: &str, is_quoted: bool, value: &DeValue) -> Result<usize, String> {
    if !is_quoted && let Some(message) = explain_unquoted(key, value, FORMAT.table) {
        return Err(message);
    }
    check_key(key)?;
    positive(value).map_err(|actual| {
        let hint = if key == IGNORE_KEY {
            " This key belongs under `[records]`."
        } else if let DeValue::Table(_) = value {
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

/// A mistake in the `[records]` table, with its place in the file.
type Misplaced = (Range<usize>, String);
/// The position of a type of record, with a place in the file.
type TypePlace = (usize, Range<usize>);

/// Reads the `[records]` table. A default type keeps what the table leaves out.
/// Also gives each type with a folder that is not a default, by its position, and
/// the place of that setting.
fn record_rules(
    table: &DeTable,
    source: &Source,
) -> Result<(RecordRules, Vec<TypePlace>), Misplaced> {
    let mut limit = DEFAULT_RECORD_LIMIT;
    let mut ignored = IgnoredIds::default();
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
        if name == IGNORE_KEY {
            let found = IgnoredIds::read(value.get_ref(), |place| source.line_of(place));
            ignored = found.map_err(|(place, message)| (place.unwrap_or(key.span()), message))?;
            continue;
        }
        let DeValue::Table(settings) = value.get_ref() else {
            let next_step = match nearest(name, ["limit", IGNORE_KEY]) {
                Some(key) => format!("Did you mean `{key}`?"),
                None => {
                    "The only keys are `limit` and `ignore_ids_in`, and each type of record has a \
                         table of its own, such as `[records.decision]`."
                        .to_owned()
                }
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
    let rules = RecordRules {
        types,
        limit,
        ignored: Rc::new(ignored),
    };
    Ok((rules, folders))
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
                _ if name == IGNORE_KEY => format!(
                    "It is for all types, so write it directly under `[records]`, above \
                     `[records.{}]`.",
                    record_type.name
                ),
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

/// Finds mistakes in a path or glob, and says which one has them.
fn check_key(key: &str) -> Result<(), String> {
    patterns::check(key)
        .map_err(|mistake| format!("\"{key}\" {} {}", mistake.problem, mistake.next_step))
}
