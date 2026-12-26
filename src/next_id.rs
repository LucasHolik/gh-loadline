//! Chooses the ID for a new record, so that no two records get the same one.

use std::collections::{HashMap, HashSet};

use crate::check::Report;
use crate::citations::Citations;
use crate::config::RecordType;
use crate::findings::{Finding, Severity};
use crate::records::{FEWEST_DIGITS, Records};
use crate::repo::{FilePath, ReadError, Repo};
use crate::text::{count, excerpt, list_in_words};
use crate::tokens;

/// A mention with more digits is probably not an ID, but a date such as
/// `ADR-20261224`. Following it would make every later ID as long.
const MOST_DIGITS_MENTIONED: usize = 6;

/// An ID that nothing uses, as far as anyone can tell.
pub struct NextId {
    pub id: String,
    /// What it follows, if that is not a record.
    pub follows: Option<Mention>,
    /// Why it is not the one that somebody might expect, and what could not be
    /// looked at. Each is one line that is safe to print.
    pub notes: Vec<String>,
}

/// The highest ID that a Markdown file mentions, if no record has one as high.
pub struct Mention {
    pub id: String,
    /// The first place that has it.
    pub path: FilePath,
    pub line: usize,
    /// Whether backticks around it in every place would stop IDs from following it.
    pub can_be_code: bool,
}

/// The number in an ID.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Number {
    value: u64,
    /// How many digits it was written with, such as 4 for `ADR-0012`.
    digits: usize,
}

/// Finds the next ID of a type: one more than the highest that a record has, here
/// or in any branch, or that a Markdown file mentions, such as a log that has not
/// been imported (E-082). It has as many digits as that one, and at least three.
///
/// An ID that only code mentions is not followed but passed over, because text in
/// code is more often unrelated, such as `HTTP-404`. The error is safe to print.
pub fn find(repo: &Repo, records: &Records, own_type: &RecordType) -> Result<NextId, String> {
    let prefix = own_type.prefix.as_str();
    let too_high = |id: &str| {
        format!(
            "there is no ID after {}, which is the highest that this repository has. Give that \
             record a lower one, or choose another `prefix` for the type `{}` in loadline.toml.",
            excerpt(id),
            own_type.name
        )
    };

    let names = repo
        .names_in(&own_type.folder)
        .map_err(|error| error.to_string())?;
    let usable = records.all().iter().map(|own| own.id.as_str());
    let others = records.unreadable().iter().chain(records.doubtful());
    let ids = usable.chain(others.filter_map(|own| own.id.as_deref()));
    let mut highest = Number {
        value: 0,
        digits: FEWEST_DIGITS,
    };
    for name in ids.chain(names.all.iter().map(String::as_str)) {
        if let Some(digits) = digits_at_start(name, prefix) {
            let own =
                Number::parse(digits).ok_or_else(|| too_high(&format!("{prefix}-{digits}")))?;
            highest = highest.max(own);
        }
    }

    let mut mentions = Mentions::find(repo, records, prefix);
    let mut notes = Vec::new();
    let above = mentions.highest.take();
    let above = above.filter(|(number, _)| number.value > highest.value);
    let follows = above.map(|(number, mention)| {
        highest = number;
        mention
    });
    let mut passed_over = Vec::new();
    let mut next = highest;
    let next = loop {
        let value = next.value.checked_add(1);
        next.value = value.ok_or_else(|| too_high(&next.with(prefix)))?;
        match mentions.in_code.get(&next.value) {
            Some(place) => passed_over.push((next, place)),
            None => break next,
        }
    };
    if !passed_over.is_empty() {
        let named = list_in_words(&passed_over, |(own, place)| {
            format!("{} ({place})", own.with(prefix))
        });
        notes.push(format!(
            "note: passed over {named}, because code mentions what no record has."
        ));
    }
    notes.extend(names.gaps.iter().map(|gap| format!("warning: {gap}")));
    notes.extend(mentions.explain_unreadable(prefix));
    let left_out = repo
        .left_out()
        .iter()
        .filter(|own| own.is_markdown())
        .count();
    if left_out > 0 {
        notes.push(format!(
            "note: a sparse checkout left out {}. Their names count, but an ID that only their \
             text mentions does not.",
            count(left_out, "Markdown file")
        ));
    }
    Ok(NextId {
        id: next.with(prefix),
        follows,
        notes,
    })
}

impl Mention {
    /// Explains why the ID follows this, for whoever wonders. Safe to print. `before`
    /// is what `check` found without the new ID.
    pub fn explain(&self, before: &Report) -> String {
        let next_step = if self.has(Severity::Error, before) {
            "`loadline check` already failed because of that. Run it to see what to do."
        } else {
            "That is probably an entry of a log, and then there is nothing to do."
        };
        format!(
            "note: the ID follows {}, which {}:{} mentions, although no record has it. {next_step}",
            self.id, self.path, self.line
        )
    }

    /// Whether a report has a finding of this severity about it.
    pub fn has(&self, severity: Severity, report: &Report) -> bool {
        let mut found = report.findings();
        found.any(|own| own.severity() == severity && self.is_meant_by(own))
    }

    /// Whether a finding is about this ID in the same file.
    pub fn is_meant_by(&self, finding: &Finding) -> bool {
        // The name of the file may have an ID too.
        let start = format!("{}:", self.path);
        let Some(rest) = finding.message().strip_prefix(&start) else {
            return false;
        };
        // It may be a part of a longer ID.
        let ends = |next: Option<char>| next.is_none_or(|next| !next.is_ascii_alphanumeric());
        let mut places = rest.match_indices(&self.id);
        places.any(|(place, id)| {
            let after = &rest[place + id.len()..];
            ends(rest[..place].chars().next_back()) && ends(after.chars().next())
        })
    }
}

impl Number {
    /// Nothing if it is too large.
    fn parse(digits: &str) -> Option<Self> {
        Some(Self {
            value: digits.parse().ok()?,
            // No number needs more, and one could have thousands of zeros.
            digits: digits.len().min(u64::MAX.to_string().len()),
        })
    }

    fn with(self, prefix: &str) -> String {
        let width = self.digits.max(FEWEST_DIGITS);
        format!("{prefix}-{:0width$}", self.value)
    }
}

/// The digits of the ID that a name starts with. Fewer than an ID needs are taken
/// too, because whoever sees `D-12-x.md` takes 12 for used.
pub fn digits_at_start<'n>(name: &'n str, prefix: &str) -> Option<&'n str> {
    let rest = name.strip_prefix(prefix)?.strip_prefix('-')?;
    let end = rest.find(|next: char| !next.is_alphanumeric());
    let digits = &rest[..end.unwrap_or(rest.len())];
    let is_number = !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit());
    is_number.then_some(digits)
}

/// The IDs of one type that the text of files has.
#[derive(Default)]
struct Mentions {
    /// The highest in a Markdown file.
    highest: Option<(Number, Mention)>,
    /// Every number that any other file has, with the first place.
    in_code: HashMap<u64, String>,
    /// Markdown files that could not be searched.
    unreadable: Vec<FilePath>,
}

impl Mentions {
    fn find(repo: &Repo, records: &Records, prefix: &str) -> Self {
        let prefixes = HashSet::from([prefix.to_owned()]);
        let citations = Citations::with_prefixes(records, &prefixes);
        let mut found = Self::default();
        for path in repo.files() {
            let is_markdown = path.is_markdown();
            let (real, contents) = match repo.locate_and_read(path) {
                Ok(read) => read,
                Err(ReadError::Io(_) | ReadError::TooLarge { .. })
                    if is_markdown && !records.ignores_ids_in(path) =>
                {
                    found.unreadable.push(path.clone());
                    continue;
                }
                // Code only matters for what it seems to cite, so that is all.
                Err(_) => continue,
            };
            if records.is_set_apart(path) || tokens::is_binary(&contents) {
                continue;
            }
            // The setting is about the file itself, which is searched too.
            let own_path = repo.own_path(path, &real);
            if own_path != path && records.ignores_ids_in(own_path) {
                continue;
            }
            for own in citations.in_use(path, &String::from_utf8_lossy(&contents)) {
                let digits = digits_at_start(own.id, prefix);
                let digits = digits.filter(|own| own.len() <= MOST_DIGITS_MENTIONED);
                let Some(number) = digits.and_then(Number::parse) else {
                    continue;
                };
                if !is_markdown {
                    let place = || format!("{path}:{}", own.line);
                    found.in_code.entry(number.value).or_insert_with(place);
                    continue;
                }
                match &mut found.highest {
                    Some((highest, _)) if number.value < highest.value => {}
                    // The same with fewer or more digits is the same record.
                    Some((highest, mention)) if number.value == highest.value => {
                        highest.digits = highest.digits.max(number.digits);
                        mention.can_be_code &= own.can_be_code;
                    }
                    highest => {
                        let mention = Mention {
                            id: own.id.to_owned(),
                            path: path.clone(),
                            line: own.line,
                            can_be_code: own.can_be_code,
                        };
                        *highest = Some((number, mention));
                    }
                }
            }
        }
        found
    }

    fn explain_unreadable(&self, prefix: &str) -> Option<String> {
        (!self.unreadable.is_empty()).then(|| {
            format!(
                "warning: {} could not be searched for higher IDs that start with {prefix}-: {}.",
                count(self.unreadable.len(), "file"),
                list_in_words(&self.unreadable, FilePath::to_string)
            )
        })
    }
}
