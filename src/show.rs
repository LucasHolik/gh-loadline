//! The `show` command: prints records whole, given their IDs.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use crate::config::Config;
use crate::json::{self, Value};
use crate::layout::{self, and_more, texts};
use crate::records::{Lost, Problem, Record, Records, Unreadable};
use crate::repo::{FilePath, Repo};
use crate::text::{
    count, excerpt, list_and_more, list_at_most, list_in_words, printable, thousands,
};

/// The most IDs or files that one line names, apart from what is in a record itself.
const MOST_IN_LINE: usize = 10;
/// The most files without an ID that are named because one may be meant.
const MOST_WITHOUT_ID: usize = 5;
/// The most `unreplaced_records` of one record in JSON. Where many records supersede
/// each other, each of them has all the others.
const MOST_UNREPLACED: usize = 10;
/// Why nothing is known if a record is superseded, but `Records` says that it is not.
const SHARED_ID: &str = "another file has this ID and another status";

/// The records that were asked for, and what is wrong with the rest.
pub struct Shown<'r> {
    records: &'r Records,
    /// Those that can be printed, with their bodies, in the order asked.
    printed: Vec<(&'r Record, String)>,
    /// Files that have an ID which was asked for, but cannot be used.
    unusable: Vec<Unusable<'r>>,
    missing: Vec<Missing<'r>>,
    /// Files whose IDs nobody can tell, if any was missing.
    without_id: Vec<&'r Unreadable>,
    /// Sentences about records that may be missing from `records`. Safe to print.
    not_listed: Vec<String>,
    /// Sentences about files that may be meant but were not looked at, or may be
    /// confused with one that is printed. Safe to print.
    gaps: Vec<String>,
    no_records_in: Option<&'r [String]>,
}

struct Unusable<'r> {
    id: &'r str,
    file: &'r FilePath,
    problem: Problem,
}

/// An ID that no record has.
struct Missing<'r> {
    /// As it was typed. Not safe to print.
    id: String,
    message: String,
    next_step: String,
    /// The IDs that may have been meant.
    nearest: Vec<&'r str>,
}

/// Every file that may be a record, by the IDs in it and in its name.
struct Index<'r> {
    files: BTreeMap<&'r str, Vec<File<'r>>>,
    /// The IDs in small letters, each with those that it stands for.
    in_lower_case: HashMap<String, Vec<&'r str>>,
}

#[derive(Clone, Copy)]
enum File<'r> {
    Record(&'r Record),
    Unusable(&'r Unreadable),
}

/// Finds the records with these IDs, as they were typed. Each is given once.
pub fn find<'r>(repo: &Repo, config: &Config, records: &'r Records, typed: &[String]) -> Shown<'r> {
    let index = Index::new(records);
    let mut shown = Shown {
        records,
        no_records_in: no_records_in(records, &index),
        printed: Vec::new(),
        unusable: Vec::new(),
        missing: Vec::new(),
        without_id: Vec::new(),
        not_listed: (records.explain_left_out().into_iter())
            .chain(layout::explain_git_warnings(repo))
            .collect(),
        gaps: Vec::new(),
    };
    let mut known = HashSet::new();
    for typed in typed {
        let id = index.resolve(typed);
        if !known.insert(id.unwrap_or(typed)) {
            continue;
        }
        match id {
            Some(id) => shown.add(repo, id, &index.files[id]),
            None => {
                let missing = explain_missing(&shown, repo, config, &index, typed);
                shown.missing.push(missing);
            }
        }
    }
    if !shown.missing.is_empty() {
        let unreadable = records.unreadable().iter();
        let has_no_id = |own: &&Unreadable| records.ids_in(&own.file).is_none_or(<[_]>::is_empty);
        shown.without_id = unreadable.filter(has_no_id).collect();
    }
    let is_lost = |own: &Record| !records.successors(&own.id).unknown.is_empty();
    // Finding what replaced thousands of records takes long, so it comes last.
    if !shown.not_listed.is_empty()
        && (!shown.missing.is_empty() || shown.printed.iter().any(|(own, _)| is_lost(own)))
    {
        shown.gaps.extend(shown.not_listed.iter().cloned());
    }
    shown
}

impl<'r> Index<'r> {
    fn new(records: &'r Records) -> Self {
        let readable = records
            .all()
            .iter()
            .map(|own| (&own.file, File::Record(own)));
        let others = records.unreadable().iter().chain(records.doubtful());
        let others = others.map(|own| (&own.file, File::Unusable(own)));
        let mut files: BTreeMap<&str, Vec<File>> = BTreeMap::new();
        for (path, file) in readable.chain(others) {
            // The two may be the same.
            let ids: BTreeSet<_> = records.ids_in(path).into_iter().flatten().collect();
            for id in ids {
                files.entry(id).or_default().push(file);
            }
        }
        let mut in_lower_case: HashMap<String, Vec<&str>> = HashMap::new();
        for id in files.keys() {
            in_lower_case
                .entry(id.to_ascii_lowercase())
                .or_default()
                .push(id);
        }
        Self {
            files,
            in_lower_case,
        }
    }

    /// The ID that somebody typed, even in the wrong letter case if that can only
    /// mean one.
    fn resolve(&self, typed: &str) -> Option<&'r str> {
        if let Some((id, _)) = self.files.get_key_value(typed) {
            return Some(id);
        }
        match &self.in_lower_case.get(&typed.to_ascii_lowercase())?[..] {
            [id] => Some(id),
            _ => None,
        }
    }

    /// The IDs that somebody may have meant, and whether they have the same number.
    /// Otherwise, there is only the one with the nearest.
    fn nearest(&self, typed: &str) -> (Vec<&'r str>, bool) {
        let Some((prefix, number)) = parts(typed) else {
            return (Vec::new(), false);
        };
        let value = |number: &str| number.parse().unwrap_or(u128::MAX);
        let wanted: u128 = value(number);
        let known = self.files.keys().filter_map(|id| {
            let (own, number) = id.split_once('-')?;
            let is_same = prefix.is_empty() || own.eq_ignore_ascii_case(prefix);
            is_same.then(|| (value(number).abs_diff(wanted), *id))
        });
        let known: Vec<_> = known.collect();
        let same = known.iter().filter(|(distance, _)| *distance == 0);
        let same: Vec<_> = same.map(|&(_, id)| id).collect();
        if !same.is_empty() {
            return (same, true);
        }
        let nearest = known.into_iter().min().filter(|_| !prefix.is_empty());
        (nearest.map(|(_, id)| id).into_iter().collect(), false)
    }
}

/// The prefix and the number in something like an ID, such as `adr-12`, `#ADR-012`,
/// `ADR012`, `12` or the path of a file.
fn parts(typed: &str) -> Option<(&str, &str)> {
    let name = typed.rsplit(['/', '\\']).next().unwrap_or_default();
    let is_other = |letter: char| !letter.is_alphanumeric();
    let name = name.trim_start_matches(is_other);
    let is_digit = |letter: char| letter.is_ascii_digit();
    let (prefix, number) = name.split_once('-').unwrap_or_else(|| {
        let name = name.trim_end_matches(is_other);
        name.split_at(name.trim_end_matches(is_digit).len())
    });
    let end = number.find(|letter| !is_digit(letter));
    let number = &number[..end.unwrap_or(number.len())];
    (!number.is_empty()).then(|| (prefix.trim_end_matches(is_other), number))
}

/// Says that no record has an ID, without a claim that goes too far, and what to do.
fn explain_missing<'r>(
    shown: &Shown<'r>,
    repo: &Repo,
    config: &Config,
    index: &Index<'r>,
    typed: &str,
) -> Missing<'r> {
    let records = shown.records;
    let no_record = shown.no_record();
    let mut id = excerpt(typed);
    let is_plain = |letter: char| letter.is_alphanumeric() || letter == '-';
    if id.is_empty() || !id.chars().all(is_plain) {
        id = format!("`{id}`");
    }
    if records.exists(typed) {
        let file = file_named_after(repo, config, typed);
        let file = file.map_or("a file".to_owned(), ToString::to_string);
        return Missing {
            id: typed.to_owned(),
            message: format!(
                "{no_record} has the ID {id}, although the name of {file} starts with it."
            ),
            next_step: "A record is a Markdown file, and not a link to another record or to a \
                        folder."
                .to_owned(),
            nearest: Vec::new(),
        };
    }

    let mut message = format!("{no_record} has the ID {id}");
    let in_other_case = index.in_lower_case.get(&typed.to_ascii_lowercase());
    let (nearest, is_same) = match in_other_case {
        Some(ids) => (ids.clone(), true),
        None => index.nearest(typed),
    };
    let next_step = if let Some(folders) = no_records_in(records, index) {
        let folders = list_in_words(folders, |folder| excerpt(folder));
        message.push_str(&format!(", because Loadline found none in {folders}"));
        "Each record is a Markdown file of its own, whose name starts with its ID.".to_owned()
    } else if is_same {
        let names = list_at_most(MOST_IN_LINE, &nearest, |id| (*id).to_owned());
        format!("Did you mean {}?", names.replace(", ", " or "))
    } else if let Some(nearest) = nearest.first() {
        format!("The nearest is {nearest}.")
    } else {
        let mut prefixes = BTreeMap::new();
        for id in index.files.keys() {
            prefixes.insert(id.split_once('-').map(|(prefix, _)| prefix), *id);
        }
        let examples: Vec<_> = prefixes.into_values().collect();
        match examples[..] {
            [] => "An ID is a prefix, a hyphen and three or more digits.".to_owned(),
            _ => {
                let examples = list_at_most(MOST_IN_LINE, &examples, |id| (*id).to_owned());
                format!("IDs in this repository look like {examples}.")
            }
        }
    };
    Missing {
        id: typed.to_owned(),
        message: message + ".",
        next_step,
        nearest,
    }
}

/// The folders where records were looked for, if no file may be one.
fn no_records_in<'r>(records: &'r Records, index: &Index) -> Option<&'r [String]> {
    let folders = records.searched_in_vain();
    folders.filter(|_| index.files.is_empty())
}

/// A file next to records whose name starts with an ID, although it is none.
fn file_named_after<'r>(repo: &'r Repo, config: &Config, id: &str) -> Option<&'r FilePath> {
    let folders = config.record_types().iter().map(|own| &own.folder);
    let is_named = |file: &&FilePath| {
        let path: &std::path::Path = file.as_ref();
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let rest = name.strip_prefix(id);
        rest.is_some_and(|rest| !rest.starts_with(char::is_alphanumeric))
            && folders.clone().any(|folder| path.starts_with(folder))
    };
    repo.files().iter().chain(repo.left_out()).find(is_named)
}

impl<'r> Shown<'r> {
    /// Starts a sentence about an ID, without a claim about files that were not listed.
    fn no_record(&self) -> &'static str {
        if self.not_listed.is_empty() {
            "No record"
        } else {
            "No record here"
        }
    }

    /// Adds everything that these files, which have one ID, say.
    fn add(&mut self, repo: &Repo, id: &'r str, files: &[File<'r>]) {
        let mut named_only = Vec::new();
        let mut printed = Vec::new();
        let mut is_found = false;
        for &file in files {
            let (file, problem) = match file {
                File::Record(record) if record.id != id => {
                    named_only.push(record);
                    continue;
                }
                File::Record(record) => match layout::body(repo, record) {
                    Ok(body) => {
                        printed.push(&record.file);
                        self.printed.push((record, body));
                        continue;
                    }
                    // Somebody has changed it a moment ago.
                    Err(error) => {
                        let problem = Problem::cannot_be_read(&record.file, &error);
                        (&record.file, problem)
                    }
                },
                File::Unusable(own) => (&own.file, own.problem.clone()),
            };
            is_found = true;
            self.unusable.push(Unusable { id, file, problem });
        }
        is_found |= !printed.is_empty();
        if printed.len() > 1 {
            self.gaps.push(format!(
                "{} files have the ID {id}, and each is printed below: {}.",
                thousands(printed.len()),
                list_at_most(MOST_IN_LINE, &printed, ToString::to_string)
            ));
        }
        if named_only.is_empty() {
            return;
        }
        let names = list_at_most(MOST_IN_LINE, &named_only, |own| {
            format!("{} (`id: {}`)", own.file, own.id)
        });
        if is_found {
            self.gaps.push(format!(
                "{id} also starts the name of a file with another ID, which is not printed: {names}."
            ));
            return;
        }
        let others: Vec<_> = named_only.iter().map(|own| &*own.id).collect();
        self.missing.push(Missing {
            id: id.to_owned(),
            message: format!(
                "{} has the ID {id}, although it starts the name of {names}.",
                self.no_record()
            ),
            next_step: format!(
                "Correct whichever is wrong. `loadline show {}` prints what is there.",
                others[0]
            ),
            nearest: others,
        });
    }

    /// Whether everything that was asked for is printed.
    pub fn is_complete(&self) -> bool {
        self.unusable.is_empty() && self.missing.is_empty()
    }

    /// What is wrong comes first, because nobody would see it below a long record.
    pub fn to_text(&self) -> String {
        let mut lines = Vec::new();
        for own in &self.missing {
            lines.push(format!("error: {} {}", own.message, own.next_step));
        }
        for own in &self.unusable {
            let explained = own.problem.explain();
            lines.push(format!("error: {} cannot be printed. {explained}", own.id));
        }
        if !self.without_id.is_empty() {
            let (records, them) = match self.without_id.len() {
                1 => ("The ID of 1 record".to_owned(), "it may be"),
                many => (
                    format!("The IDs of {}", count(many, "record")),
                    "one of them may be",
                ),
            };
            lines.push(format!(
                "note: {records} cannot be read, so {them} what you look for:"
            ));
            let named = self.without_id.iter().take(MOST_WITHOUT_ID);
            lines.extend(named.map(|own| format!("- {}", own.problem.explain())));
            let more = self.without_id.len().saturating_sub(MOST_WITHOUT_ID);
            lines.extend((more > 0).then(|| and_more(more)));
        }
        lines.extend(self.gaps.iter().map(|gap| format!("note: {gap}")));

        let mut paragraphs = Vec::new();
        if !lines.is_empty() {
            paragraphs.push(lines.join("\n"));
        }
        for (record, body) in &self.printed {
            paragraphs.push(layout::whole(record, &self.relations(record), body));
        }
        paragraphs.join("\n\n")
    }

    /// Lines about what a record replaced, what replaced it, and where it applies.
    fn relations(&self, record: &Record) -> Vec<String> {
        let mut lines = Vec::new();
        if record.is_superseded() {
            let next = self.records.successors(&record.id);
            let more = (next.known.len() + next.unknown.len()).saturating_sub(MOST_IN_LINE);
            let known = next.known.iter().map(|own| own.id.clone());
            let unknown = next.unknown.iter().map(|lost| explain_lost(record, lost));
            let mut named: Vec<_> = known.chain(unknown).take(MOST_IN_LINE).collect();
            if named.is_empty() {
                named.push(format!("not known, because {SHARED_ID}"));
            }
            lines.push(format!("Superseded by: {}", list_and_more(&named, more)));
        }
        // These are in the record, so nothing is cut.
        if !record.supersedes.is_empty() {
            lines.push(format!("Supersedes: {}", record.supersedes.join(", ")));
        }
        if !record.paths.is_empty() {
            let paths = record.paths.iter().map(|own| {
                let pattern = printable(&own.text);
                // Otherwise it would look like two.
                if pattern.contains(',') {
                    format!("\"{pattern}\"")
                } else {
                    pattern
                }
            });
            let paths: Vec<_> = paths.collect();
            lines.push(format!("Paths: {}", paths.join(", ")));
        }
        lines
    }

    pub fn to_json(&self) -> Value {
        let printed = self.printed.iter().map(|(record, body)| {
            let tokens = self.records.tokens(&record.file);
            let mut fields = layout::fields(record, record.title.clone(), tokens);
            let paths = record.paths.iter().map(|own| &own.text);
            fields.push(("paths", Value::List(texts(paths))));
            fields.push(("supersedes", Value::List(texts(&record.supersedes))));
            if record.is_superseded() {
                let next = self.records.successors(&record.id);
                let known = next.known.iter().map(|own| &own.id);
                fields.push(("replaced_by", Value::List(texts(known))));
                let unknown = next.unknown.iter().take(MOST_UNREPLACED).map(|lost| {
                    let mut fields = vec![("id", lost.record.id.as_str().into())];
                    fields.extend(layout::lost(lost));
                    Value::Object(fields)
                });
                let mut unknown: Vec<_> = unknown.collect();
                if next.known.is_empty() && unknown.is_empty() {
                    let mut fields = vec![("id", record.id.as_str().into())];
                    let reason = format!("Not known, because {SHARED_ID}.");
                    fields.push(("message", Value::Text(reason)));
                    unknown.push(Value::Object(fields));
                }
                fields.push(("unreplaced_records", Value::List(unknown)));
                let more = next.unknown.len().saturating_sub(MOST_UNREPLACED);
                fields
                    .extend((more > 0).then_some(("more_unreplaced_records", Value::Number(more))));
            }
            fields.push(("body", body.as_str().into()));
            Value::Object(fields)
        });
        let missing = self.missing.iter().map(|own| {
            Value::Object(vec![
                ("id", own.id.as_str().into()),
                ("message", own.message.as_str().into()),
                ("next_step", own.next_step.as_str().into()),
                ("nearest", Value::List(texts(&own.nearest))),
            ])
        });
        let unusable = self.unusable.iter();
        let unusable = unusable.map(|own| layout::unusable(Some(own.id), own.file, &own.problem));
        let without_id = self.without_id.iter();
        let without_id = without_id.map(|own| layout::unusable(None, &own.file, &own.problem));
        let mut fields = vec![
            ("missing_records", Value::List(missing.collect())),
            (
                "unreadable",
                Value::List(unusable.chain(without_id).collect()),
            ),
            ("gaps", Value::List(texts(&self.gaps))),
            ("records", Value::List(printed.collect())),
        ];
        fields.extend(
            self.no_records_in
                .map(|folders| ("no_records_in", Value::List(texts(folders)))),
        );
        let status = if self.is_complete() {
            "passed"
        } else {
            "failed"
        };
        json::document(status, fields)
    }
}

/// Says that what replaced a record, or one that replaced it, is not known.
fn explain_lost(record: &Record, lost: &Lost) -> String {
    let files = list_in_words(&lost.clues.perhaps_by, ToString::to_string);
    if !lost.clues.also_by.is_empty() {
        return format!("perhaps {files}");
    }
    let mut what = "a record that is not known".to_owned();
    if !files.is_empty() {
        what.push_str(&format!(", perhaps {files}"));
    }
    if lost.record.id == record.id {
        what
    } else {
        format!("{} (itself superseded by {what})", lost.record.id)
    }
}
