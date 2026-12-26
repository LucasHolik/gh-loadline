//! Works out types of record for logs whose IDs no type has, such as `BUG-012`, as lines
//! for `loadline.toml`. Nothing is offered that has not been tried.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt::Write;

use super::split::Split;
use super::status::{self, WORDS};
use crate::citations::ids_in;
use crate::config::{Config, FILE as CONFIG_FILE, Group, RecordType, default_types};
use crate::findings::{Finding, Severity};
use crate::records::{FEWEST_DIGITS, Records};
use crate::repo::{FilePath, Repo};
use crate::tokens;

/// The fewest entries that make a document a log of its own.
const FEWEST_ENTRIES: usize = 3;
/// How many numbers there may be for each entry of a log, so that the IDs are its own and
/// not those of some tracker.
const MOST_NUMBERS: usize = 10;
/// The lowest number of a log is at most this.
const HIGHEST_START: usize = 10;
/// How many names for a type are tried.
const MOST_NAMES: usize = 5;

/// Logs that `import` accepts as soon as the config has some more types.
pub struct Foreign {
    /// The lines to add at the end of the config.
    pub lines: String,
    /// The path of each, with the number of its entries and the first of their IDs.
    pub logs: Vec<(FilePath, usize, String)>,
}

/// What a type is made of, if the config has none for a prefix.
struct Pattern {
    /// The built-in type that this is, if it has this meaning.
    built_in: Option<&'static str>,
    statuses: Vec<(Group, String)>,
}

/// A log, as far as it matters here.
struct Source<'t> {
    path: &'t FilePath,
    text: &'t str,
}

/// Finds logs with IDs of their own in all documents. Only those are named that are clearly
/// logs of decisions, bugs and the like: several headings with numbers from the start on,
/// and a prefix or a file name that says what they are. IDs that mean something else in
/// another log are left out, because a citation could mean either.
pub fn find(repo: &Repo, config: &Config, records: &Records) -> Option<Foreign> {
    let known: HashSet<&str> = config
        .record_types()
        .iter()
        .map(|own| own.prefix.as_str())
        .collect();
    // The text and the numbers of each log, by prefix.
    let mut found: BTreeMap<String, Vec<(FilePath, String, BTreeSet<usize>)>> = BTreeMap::new();
    for (path, text) in documents(repo, records) {
        for (prefix, numbers) in headings(&text) {
            let is_log = numbers.len() >= FEWEST_ENTRIES && !known.contains(prefix);
            if is_log && is_known_kind(prefix, &path) {
                let own = found.entry(prefix.to_owned()).or_default();
                own.push((path.clone(), text.clone(), numbers));
            }
        }
    }
    found.retain(|_, logs| {
        let all: BTreeSet<usize> = logs.iter().flat_map(|(.., own)| own).copied().collect();
        let entries: usize = logs.iter().map(|(.., own)| own.len()).sum();
        let (first, last) = (all.first().copied(), all.last().copied());
        entries == all.len()
            && first.is_some_and(|own| own <= HIGHEST_START)
            && last.is_some_and(|own| own <= entries.saturating_mul(MOST_NUMBERS))
    });

    let mut types = Types::new(repo, config, records)?;
    let mut logs = Vec::new();
    for (prefix, own) in &found {
        let sources = own.iter().map(|(path, text, _)| Source { path, text });
        let sources: Vec<_> = sources.collect();
        let is_accepted = |types: &Types| {
            own.iter().all(|(path, text, numbers)| {
                let log = super::work_out(
                    &types.repo,
                    &types.config,
                    &types.records,
                    path.clone(),
                    text.clone(),
                    None,
                );
                log.is_ok_and(|log| {
                    let ids = log.drafts.iter().map(|own| &own.entry.id);
                    let ids = ids.filter(|own| own.split('-').next() == Some(prefix));
                    let is_clear = log.drafts.iter().all(|own| own.clash.is_none());
                    is_clear && log.split.underlined.is_empty() && ids.count() == numbers.len()
                })
            })
        };
        if types.add(prefix, &sources, is_accepted) {
            for (path, text, numbers) in own {
                let ids = ids_in(text, &HashSet::from([prefix.clone()])).next();
                let first = ids.map_or(String::new(), |(_, own)| own.to_owned());
                logs.push((path.clone(), numbers.len(), first));
            }
        }
    }
    (!logs.is_empty()).then_some(Foreign {
        lines: types.lines,
        logs,
    })
}

/// The lines to add to the config for the entries of one log with these prefixes. None if
/// nothing that was tried works.
pub fn lines_for(
    repo: &Repo,
    config: &Config,
    records: &Records,
    (path, text): (&FilePath, &str),
    prefixes: &[&str],
) -> Option<String> {
    let mut types = Types::new(repo, config, records)?;
    let source = [Source { path, text }];
    let all = prefixes.iter().all(|own| types.add(own, &source, |_| true));
    all.then_some(types.lines)
}

/// The config with the types that were added to it, and the repository with that.
struct Types {
    repo: Repo,
    config: Config,
    records: Records,
    path: FilePath,
    /// The text of the config.
    text: String,
    /// What was added to it.
    lines: String,
}

impl Types {
    fn new(repo: &Repo, config: &Config, records: &Records) -> Option<Self> {
        let (path, text) = if config.has_file() {
            let (path, contents) = repo.locate_and_read(CONFIG_FILE).ok()?;
            (path, String::from_utf8(contents).ok()?)
        } else {
            let path = FilePath::from_the_top(CONFIG_FILE.as_ref());
            (path, "version = 1\n".to_owned())
        };
        let own = Self::load(repo, path, text, String::new())?;
        // Without a file, this one is the start of the new one.
        (errors(&own.records) == errors(records)).then_some(own)
    }

    fn load(repo: &Repo, path: FilePath, text: String, lines: String) -> Option<Self> {
        let whole = format!("{text}\n{lines}");
        let repo = repo.with([(&path, whole.as_bytes())]);
        let config = Config::load(&repo).ok()?;
        let records = Records::load(&repo, &config);
        Some(Self {
            repo,
            config,
            records,
            path,
            text,
            lines,
        })
    }

    /// Adds a type for a prefix, given the logs that have it, if there is one with which no
    /// file becomes a broken record and that is accepted.
    fn add(&mut self, prefix: &str, logs: &[Source], is_accepted: impl Fn(&Self) -> bool) -> bool {
        let Some(first) = logs.first() else {
            return false;
        };
        let pattern = Pattern::of(prefix, first.path);
        let used = self.statuses_in(prefix, &pattern, logs);
        let built_in = pattern.built_in.filter(|own| self.is_unused(own));
        let built_in = built_in.map(|name| {
            let mut lines = format!("[records.{name}]\nprefix = \"{prefix}\"\n");
            add_statuses(&mut lines, &pattern.statuses, &used, false);
            lines
        });
        let name = prefix.to_ascii_lowercase();
        let names = (1..=MOST_NAMES).map(|number| match number {
            1 => name.clone(),
            _ => format!("{name}-{number}"),
        });
        let is_free = |name: &String| {
            let mut types = self.config.record_types().iter();
            types.all(|own| own.name != *name)
        };
        let own = names.filter(is_free).map(|name| {
            let mut lines =
                format!("[records.{name}]\nprefix = \"{prefix}\"\nfolder = \"docs/{name}\"\n");
            add_statuses(&mut lines, &pattern.statuses, &used, true);
            lines
        });
        let candidates: Vec<_> = built_in.into_iter().chain(own).collect();
        for new in candidates {
            let separator = if self.lines.is_empty() { "" } else { "\n" };
            let lines = format!("{}{separator}{new}", self.lines);
            let next = Self::load(&self.repo, self.path.clone(), self.text.clone(), lines);
            let is_right =
                |next: &Self| errors(&next.records) <= errors(&self.records) && is_accepted(next);
            if let Some(next) = next.filter(is_right) {
                *self = next;
                return true;
            }
        }
        false
    }

    /// Whether nothing here is of a built-in type, so that it can have other IDs.
    fn is_unused(&self, name: &str) -> bool {
        let mut types = self.config.record_types().iter();
        let Some(own) = types.find(|own| own.name == name) else {
            return false;
        };
        let prefix = HashSet::from([own.prefix.clone()]);
        !self.records.possible_prefixes().contains(&own.prefix)
            && !documents(&self.repo, &self.records).any(|(_, text)| {
                ids_in(&text, &prefix).next().is_some()
                    && !Split::new(&text, std::slice::from_ref(own))
                        .entries
                        .is_empty()
            })
    }

    /// The statuses that these logs use in headings and on lines of their own, as far as
    /// they are common words that the pattern lacks.
    fn statuses_in(
        &self,
        prefix: &str,
        pattern: &Pattern,
        logs: &[Source],
    ) -> Vec<(Group, String)> {
        // One that has no status, so that nothing gives any entry one.
        let own_type = RecordType {
            name: prefix.to_owned(),
            prefix: prefix.to_owned(),
            folder: String::new(),
            statuses: Vec::new(),
        };
        let mut types = default_types();
        types.push(own_type.clone());
        let nouns = status::nouns(&types);
        let mut used = vec![false; WORDS.len()];
        for log in logs {
            let split = Split::new(log.text, std::slice::from_ref(&own_type));
            let mut seen = HashSet::new();
            for entry in &split.entries {
                let above = entry.above.iter().filter(|own| seen.insert(own.line));
                let above: Vec<_> = above
                    .map(|own| status::Heading::new(&log.text[own.text.clone()], &nouns))
                    .collect();
                for (used, (_, word)) in used.iter_mut().zip(WORDS) {
                    let mut said = entry.said.iter().filter(|own| !own.is_title);
                    *used |= above.iter().any(|own| own.names(word))
                        || said.any(|own| status::is_same(word, &own.words));
                }
            }
        }
        let has = |word: &str| pattern.statuses.iter().any(|(_, own)| own == word);
        // There it stands for another status (D-039).
        let is_closed = |word: &str| {
            word == super::split::CLOSED && matches!(pattern.built_in, Some("decision" | "bug"))
        };
        let words = WORDS.iter().zip(used).filter(|(_, is_used)| *is_used);
        let words = words.map(|((group, word), _)| (*group, (*word).to_owned()));
        words
            .filter(|(_, word)| !has(word) && !is_closed(word))
            .collect()
    }
}

impl Pattern {
    fn of(prefix: &str, log: &FilePath) -> Self {
        let own = |statuses: &[(Group, &str)]| Self {
            built_in: None,
            statuses: statuses
                .iter()
                .map(|(group, own)| (*group, (*own).to_owned()))
                .collect(),
        };
        let built_in = |name: &'static str, is_same: bool| {
            let mut types = default_types().into_iter();
            Self {
                built_in: is_same.then_some(name),
                statuses: types
                    .find(|own| own.name == name)
                    .map_or(Vec::new(), |own| own.statuses),
            }
        };
        match (kind_of(prefix), kind_of_file(log)) {
            (Some("adr"), _) => own(&[
                (Group::Open, "proposed"),
                (Group::Active, "accepted"),
                (Group::Retired, "superseded"),
                (Group::Retired, "deprecated"),
                (Group::Retired, "rejected"),
            ]),
            (Some("debt"), _) => built_in("bug", false),
            (Some(name), _) => built_in(name, true),
            // Such as `UX-001` in a list of bugs.
            (None, Some(name)) => built_in(name, false),
            (None, None) => own(&[
                (Group::Open, "open"),
                (Group::Active, "accepted"),
                (Group::Retired, "resolved"),
                (Group::Retired, "superseded"),
                (Group::Retired, "withdrawn"),
            ]),
        }
    }
}

/// What a prefix stands for, if that is clear: a built-in type, or one of two others.
fn kind_of(prefix: &str) -> Option<&'static str> {
    Some(match &*prefix.to_ascii_uppercase() {
        "D" | "DEC" | "DECISION" | "DR" | "DL" => "decision",
        "B" | "BUG" | "BUGS" | "DEFECT" | "ISSUE" | "KI" => "bug",
        "E" | "EC" | "EDGE" => "edge-case",
        "ADR" => "adr",
        "DEBT" => "debt",
        _ => return None,
    })
}

/// The type that the name of a log speaks of.
fn kind_of_file(path: &FilePath) -> Option<&'static str> {
    let name = path.as_ref().file_stem().unwrap_or_default();
    let name = name.to_string_lossy().to_lowercase();
    let kinds = [
        ("decision", "decision"),
        ("edge", "edge-case"),
        ("bug", "bug"),
        ("issue", "bug"),
    ];
    let has_word = |word: &str| {
        let mut words = name.split(|own: char| !own.is_alphanumeric());
        words.any(|own| own.strip_suffix('s').unwrap_or(own) == word)
    };
    let found = kinds.into_iter().find(|(word, _)| has_word(word));
    found.map(|(_, kind)| kind)
}

fn is_known_kind(prefix: &str, path: &FilePath) -> bool {
    let name = path.as_ref().file_stem().unwrap_or_default();
    let name = name.to_string_lossy().to_lowercase();
    // These list what was done, by the IDs of something else.
    let is_history = ["changelog", "changes", "history", "release", "news"]
        .iter()
        .any(|own| name.contains(own));
    !is_history && (kind_of(prefix).is_some() || kind_of_file(path).is_some())
}

/// Adds the lists of statuses that a type needs: all of them, or only those that are not
/// what a built-in type has.
fn add_statuses(
    lines: &mut String,
    own: &[(Group, String)],
    used: &[(Group, String)],
    has_all: bool,
) {
    for group in Group::ALL {
        let of_group = |all: &[(Group, String)]| -> Vec<String> {
            let all = all.iter().filter(|(other, _)| *other == group);
            all.map(|(_, own)| format!("\"{own}\"")).collect()
        };
        let new = of_group(used);
        let all = [of_group(own), new.clone()].concat();
        if !new.is_empty() || has_all && !all.is_empty() {
            let _ = writeln!(lines, "{} = [{}]", group.key(), all.join(", "));
        }
    }
}

fn errors(records: &Records) -> usize {
    let is_error = |own: &&Finding| own.severity() == Severity::Error;
    records.findings().iter().filter(is_error).count()
}

/// Every listed Markdown file that can be a log, with its text.
fn documents(repo: &Repo, records: &Records) -> impl Iterator<Item = (FilePath, String)> {
    let all = repo.files().iter().filter(|own| own.is_markdown());
    let all = all.filter(|own| !records.is_set_apart(own) && records.ids_in(own).is_none());
    all.filter_map(|path| {
        let (real, contents) = repo.locate_and_read(path).ok()?;
        // One with two names is read once.
        let is_text = real == *path && !tokens::is_binary(&contents);
        let text = String::from_utf8(contents).ok().filter(|_| is_text)?;
        Some((real, text))
    })
}

/// The numbers of the IDs that headings start with, by their prefixes. This is quick, and
/// may find some in code.
fn headings(text: &str) -> BTreeMap<&str, BTreeSet<usize>> {
    let mut found: BTreeMap<&str, BTreeSet<usize>> = BTreeMap::new();
    for line in text.lines().filter(|own| own.starts_with('#')) {
        let own = line.trim_start_matches(|own: char| own.is_ascii_punctuation() || own == ' ');
        let Some((prefix, after)) = own.split_once('-') else {
            continue;
        };
        let end = after.find(|own: char| !own.is_ascii_digit());
        let digits = &after[..end.unwrap_or(after.len())];
        let is_prefix = prefix.starts_with(|own: char| own.is_ascii_uppercase())
            && prefix
                .bytes()
                .all(|own| own.is_ascii_uppercase() || own.is_ascii_digit());
        if is_prefix
            && digits.len() >= FEWEST_DIGITS
            && let Ok(number) = digits.parse()
        {
            found.entry(prefix).or_default().insert(number);
        }
    }
    found
}
