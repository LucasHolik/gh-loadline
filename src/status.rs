//! The `status` command: the open records of a repository, how many it has of each
//! kind, and the files nearest to their limits.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashSet};

use crate::config::{Config, Group, RecordType};
use crate::context;
use crate::imports::Imports;
use crate::json::{self, Value};
use crate::layout::{self, texts};
use crate::measure::{self, MOST_NOT_COUNTED, Measured};
use crate::records::{Record, Records, Unreadable};
use crate::repo::{FilePath, ReadError, Repo};
use crate::text::{count, excerpt, list_at_most, list_in_words, printable, thousands};

/// How much of each list the text shows, so that it stays on one screen. JSON has
/// all of it.
const MOST_TYPES: usize = 8;
const MOST_STATUSES: usize = 8;
const MOST_OPEN: usize = 10;
const MOST_UNREADABLE: usize = 3;
const MOST_FILES: usize = 5;
const MOST_IDS: usize = 5;

/// What there is in a repository.
pub struct Status<'r> {
    records: &'r Records,
    counts: Vec<Count<'r>>,
    /// Those that are still to be dealt with, by type, the newest first.
    open: Vec<&'r Record>,
    /// Records that cannot be used, and open and active ones with a pattern that is not
    /// valid, which are counted all the same.
    unusable: Vec<Unreadable>,
    /// Open and active records that `context` does not find in the whole repository.
    unlinked: Vec<&'r Record>,
    /// Whether every file was searched for citations of them.
    is_all_searched: bool,
    /// Every file with a limit, the one that uses most of it first.
    files: Vec<Measured>,
    /// Files with a limit whose size is not known.
    unmeasured: Vec<FilePath>,
    /// Why there is none, if that is known.
    why_nothing_measured: Option<String>,
    /// What was not looked at, as sentences that are safe to print.
    gaps: Vec<String>,
    /// Whether `check` explains what is wrong with records.
    is_checked: bool,
}

/// How many records have one status.
struct Count<'r> {
    record_type: &'r RecordType,
    group: Group,
    status: &'r str,
    number: usize,
}

pub fn find<'r>(repo: &Repo, config: &'r Config, records: &'r Records) -> Status<'r> {
    let mut files = Vec::new();
    let mut unmeasured = Vec::new();
    for (path, limit, load) in measure::all(repo, config, records, &mut Imports::new(repo)) {
        match load {
            Ok(Some(load)) if load.too_large.is_empty() => {
                files.push(Measured::new(config, records, path, limit, &load));
            }
            // As for `check`, there is nothing to measure.
            Ok(None) | Err(ReadError::Missing | ReadError::Folder) => {}
            Ok(Some(_)) | Err(_) => unmeasured.push(path),
        }
    }
    files.sort_by(Measured::compare_share);

    let (unlinked, not_searched) = context::unlinked(repo, records);
    let current = records.all().iter();
    let current = current.filter(|own| own.group != Group::Retired);
    let with_problem = current.filter_map(|own| {
        Some(Unreadable {
            file: own.file.clone(),
            id: Some(own.id.clone()),
            problem: own.problem_in_paths()?,
        })
    });
    let mut unusable = records.unreadable().to_vec();
    unusable.extend(with_problem);
    unusable.sort_by(|a, b| a.file.cmp(&b.file));
    let has_all_files = repo.left_out().is_empty();
    let mut open: Vec<_> = records.all().iter().collect();
    open.retain(|own| own.group == Group::Open);
    open.sort_by_cached_key(|own| (own.record_type, Reverse(own.number()), &own.file));
    Status {
        records,
        counts: count_all(config, records),
        open,
        unusable,
        unlinked,
        is_all_searched: has_all_files && not_searched.is_none(),
        files,
        unmeasured,
        why_nothing_measured: has_all_files.then(|| measure::why_nothing(config)),
        gaps: gaps(repo, records, not_searched),
        is_checked: config.record_limit().is_some(),
    }
}

/// Counts the records by type and status, in the order of the config.
fn count_all<'r>(config: &'r Config, records: &Records) -> Vec<Count<'r>> {
    let mut numbers: BTreeMap<(usize, &str), usize> = BTreeMap::new();
    for record in records.all() {
        *numbers
            .entry((record.record_type, &record.status))
            .or_default() += 1;
    }
    let types = config.record_types().iter().enumerate();
    let all = types.flat_map(|(position, record_type)| {
        let statuses = record_type.statuses.iter();
        statuses.map(move |(group, status)| (position, record_type, *group, status.as_str()))
    });
    let counts = all.filter_map(|(position, record_type, group, status)| {
        Some(Count {
            record_type,
            group,
            status,
            number: numbers.remove(&(position, status))?,
        })
    });
    counts.collect()
}

/// Says what the rest may be wrong about.
fn gaps(repo: &Repo, records: &Records, not_searched: Option<String>) -> Vec<String> {
    let mut gaps = Vec::from_iter(records.explain_left_out());
    let left_out = repo.left_out();
    if !left_out.is_empty() {
        let (their_sizes, they_cite) = match left_out.len() {
            1 => ("its size", "it cites"),
            _ => ("their sizes", "they cite"),
        };
        gaps.push(format!(
            "A sparse checkout left out {} in all, so nothing is said here about {their_sizes} and \
             what {they_cite}.",
            count(left_out.len(), "file")
        ));
    }
    gaps.extend(not_searched);
    let left_out: HashSet<_> = left_out.iter().collect();
    let doubtful = records.doubtful().iter();
    match doubtful.filter(|own| !left_out.contains(&own.file)).count() {
        0 => {}
        1 => gaps.push(
            "1 file next to records has a name that starts with an ID, but no frontmatter, so it \
             is not counted."
                .to_owned(),
        ),
        many => gaps.push(format!(
            "{} files next to records have names that start with an ID, but no frontmatter, so \
             they are not counted.",
            thousands(many)
        )),
    }
    gaps.extend(layout::explain_git_warnings(repo));
    gaps
}

/// Puts entries below a heading, as many as there may be, and counts the others.
fn section(heading: &str, entries: impl ExactSizeIterator<Item = String>, most: usize) -> String {
    let more = entries.len().saturating_sub(most);
    let mut lines = vec![heading.to_owned()];
    lines.extend(entries.take(most));
    if more > 0 {
        lines.push(format!(
            "{}, which `loadline status --json` lists",
            layout::and_more(more)
        ));
    }
    lines.join("\n")
}

impl Status<'_> {
    /// Writes about one screen of text.
    pub fn to_text(&self) -> String {
        let mut paragraphs = vec![self.explain_counts()];
        if !self.unusable.is_empty() {
            let all = count(self.unusable.len(), "record");
            let not_counted = self.records.unreadable().len();
            let are = if not_counted == 1 { "is" } else { "are" };
            let not_counted = match not_counted {
                0 => String::new(),
                own if own == self.unusable.len() => format!(", and {are} not counted above"),
                own => format!(", and {} of them {are} not counted above", thousands(own)),
            };
            let check = if self.is_checked {
                ". `loadline check` has every mistake"
            } else {
                ""
            };
            paragraphs.push(section(
                &format!("{all} cannot be used{not_counted}{check}:"),
                self.unusable
                    .iter()
                    .map(|own| format!("- {}", own.problem.explain())),
                MOST_UNREADABLE,
            ));
        }
        if !self.open.is_empty() {
            let heading = format!("{}:", count(self.open.len(), "open record"));
            let open = self.open.iter().map(|own| layout::line(own));
            paragraphs.push(section(&heading, open, MOST_OPEN));
        }
        paragraphs.push(self.explain_files());
        let mut notes = Vec::from_iter(self.explain_unlinked());
        notes.extend(self.gaps.iter().cloned());
        if !notes.is_empty() {
            let notes: Vec<_> = notes.iter().map(|note| format!("note: {note}")).collect();
            paragraphs.push(notes.join("\n"));
        }
        paragraphs.join("\n\n")
    }

    fn explain_counts(&self) -> String {
        if let Some(folders) = self.records.searched_in_vain() {
            let folders = list_in_words(folders, |folder| excerpt(folder));
            return format!("No records, because Loadline found none in {folders}.");
        }
        let all = self.records.all().len();
        if all == 0 {
            return "No records here that can be used.".to_owned();
        }
        let in_group = |group| {
            let counts = self.counts.iter().filter(|own| own.group == group);
            thousands(counts.map(|own| own.number).sum())
        };
        let heading = format!(
            "{}: {} open, {} active and {} retired",
            count(all, "record"),
            in_group(Group::Open),
            in_group(Group::Active),
            in_group(Group::Retired)
        );
        let types = self
            .counts
            .chunk_by(|a, b| a.record_type.name == b.record_type.name);
        let types: Vec<_> = types
            .map(|counts| {
                let statuses = list_at_most(MOST_STATUSES, counts, |own| {
                    format!("{} {}", thousands(own.number), excerpt(own.status))
                });
                format!("- {}: {statuses}", printable(&counts[0].record_type.name))
            })
            .collect();
        section(&heading, types.into_iter(), MOST_TYPES)
    }

    fn explain_files(&self) -> String {
        let mut lines = Vec::new();
        if !self.files.is_empty() {
            let over = self.files.iter().filter(|own| own.is_over()).count();
            let mut over = match over {
                0 => "none over it".to_owned(),
                _ => format!("{} over it", thousands(over)),
            };
            let in_baseline = self.files.iter().filter(|own| own.baseline.is_some());
            match in_baseline.count() {
                0 => {}
                own => over.push_str(&format!(" and {} of those in the baseline", thousands(own))),
            }
            let all = count(self.files.len(), "file");
            let files = self.files.iter().map(|file| {
                let mark = match file.baseline {
                    Some(most) if file.has_grown() => {
                        format!(", over, and over its {} in the baseline", thousands(most))
                    }
                    Some(most) if file.tokens > most => format!(
                        ", over, with {} in the baseline (up to {MOST_NOT_COUNTED} tokens of its \
                         frontmatter do not count)",
                        thousands(most)
                    ),
                    Some(most) => format!(", over, with {} in the baseline", thousands(most)),
                    None if file.is_over() => ", over".to_owned(),
                    None => String::new(),
                };
                format!("- {} {}{mark}", file.path, file.size_and_limit())
            });
            let heading = format!("{all} with a limit, {over} (estimated):");
            lines.push(section(&heading, files, MOST_FILES));
        }
        if !self.unmeasured.is_empty() {
            lines.push(format!(
                "The size of {} is not known, and there is a limit for it. `loadline check` says \
                 why.",
                list_in_words(&self.unmeasured, ToString::to_string)
            ));
        }
        if lines.is_empty() {
            return match &self.why_nothing_measured {
                Some(reason) => format!("No file with a limit, because {reason}."),
                None => "No file here with a limit.".to_owned(),
            };
        }
        lines.join("\n")
    }

    /// Names records that would be lost to whoever changes the code (E-094).
    fn explain_unlinked(&self) -> Option<String> {
        let ids = list_at_most(MOST_IDS, &self.unlinked, |own| own.id.clone());
        let (have, them) = match self.unlinked.len() {
            0 => return None,
            1 => ("record has", "it"),
            _ => ("records have", "them"),
        };
        // One that Git ignores may cite them, and leads to them if somebody asks about it.
        let no_file = if self.is_all_searched {
            "no file that Git lists"
        } else {
            "no file that was searched"
        };
        Some(format!(
            "{} open or active {have} no `paths`, and {no_file} cites {them}, so `loadline context \
             .` does not find {them}: {ids}. Add `paths` to {them}, or cite {them} in the code.",
            thousands(self.unlinked.len()),
        ))
    }

    /// Everything, with nothing cut.
    pub fn to_json(&self) -> Value {
        let list = |records: &[&Record]| {
            let entries = records.iter().map(|own| {
                let tokens = self.records.tokens(&own.file);
                Value::Object(layout::fields(own, own.title.clone(), tokens))
            });
            Value::List(entries.collect())
        };
        let counts = self.counts.iter().map(|own| {
            Value::Object(vec![
                ("type", own.record_type.name.as_str().into()),
                ("status", own.status.into()),
                ("group", own.group.key().into()),
                ("count", Value::Number(own.number)),
            ])
        });
        let unreadable = self.unusable.iter();
        let unreadable =
            unreadable.map(|own| layout::unusable(own.id.as_deref(), &own.file, &own.problem));
        let files = self.files.iter().map(Measured::to_json);
        let unmeasured = self.unmeasured.iter().map(layout::path);
        let mut fields = vec![
            ("record_counts", Value::List(counts.collect())),
            ("open_records", list(&self.open)),
            ("unlinked_records", list(&self.unlinked)),
            ("unreadable", Value::List(unreadable.collect())),
            ("files", Value::List(files.collect())),
            ("unmeasured_files", Value::List(unmeasured.collect())),
            ("gaps", Value::List(texts(&self.gaps))),
        ];
        let folders = self.records.searched_in_vain();
        fields.extend(folders.map(|folders| ("no_records_in", Value::List(texts(folders)))));
        json::document("passed", fields)
    }
}
