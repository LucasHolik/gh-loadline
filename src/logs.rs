//! Reads a Markdown log, such as a list of decisions, and works out which records it
//! would become. Its child `logs/preview.rs` describes them to a person.

mod create;
mod foreign;
mod label;
mod moved;
mod preview;
mod split;
mod status;

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::iter;
use std::path::Path;

use crate::config::{Config, FILE as CONFIG_FILE, RecordType};
use crate::frontmatter::{self, Content};
use crate::layout;
use crate::measure;
use crate::new::{not_a_status, path_for};
use crate::records::{FEWEST_DIGITS, Records, SUPERSEDED};
use crate::repo::{FilePath, ReadError, Repo};
use crate::text::{excerpt, list_at_most};
use crate::tokens;

pub use foreign::{Foreign, find as find_foreign};
use label::with_digits;
use moved::{Moved, Mover};
use preview::how_to_give_a_status;
use split::{Entry, Split, Stray, Underlined, Unknown};

/// The most prefixes that a message lists.
const MOST_PREFIXES: usize = 10;

/// A log with the records that it would become.
pub struct Log {
    /// Its real path, after symlinks.
    path: FilePath,
    text: String,
    types: Vec<RecordType>,
    drafts: Vec<Draft>,
    /// The IDs of the entries that became records before, with the same text.
    imported: Vec<String>,
    /// What the text has besides. The entries of this are in `drafts`.
    split: Split,
    /// Whether the repository has a list of files that may be over their limits.
    has_baseline: bool,
    /// Whether it has a config.
    has_config: bool,
    /// Whether `check` looks at records.
    has_table: bool,
    /// The files in `drafts` that nobody else would get, because Git ignores them.
    ignored: Vec<FilePath>,
    /// Whether an entry needs the status that somebody gave for all without one. Nothing if
    /// nobody did.
    needs_given_status: Option<bool>,
    /// Records that may be missing from what this was compared with. Each is a sentence
    /// that is safe to print.
    gaps: Vec<String>,
}

/// An entry, with the record that it would become.
struct Draft {
    entry: Entry,
    path: FilePath,
    /// All of the file. Its status is right only if the entry has one.
    contents: String,
    /// The size of the file, and the most that it may have.
    tokens: usize,
    limit: usize,
    /// What the baseline allows its path already, and whether that is too little.
    allowed: Option<usize>,
    is_outgrown: bool,
    /// What became of its links.
    moved: Moved,
    /// Why it cannot become a record yet, if a status is not all that it lacks.
    clash: Option<Clash>,
    /// Whether it is superseded, but no record says by what.
    lacks_successor: bool,
}

/// What an entry has that must be its own.
enum Clash {
    /// The lines of the first entry with the same ID.
    Repeated(usize),
    /// The file that has its ID already.
    Taken(FilePath),
    /// Its file cannot be created, because of this about its path.
    Blocked(String),
    /// Its file is there, but is no record.
    Exists,
    /// Its file is there, but Git ignores it, so it is no record.
    Unseen,
    /// Nothing can be created in its folder. This continues a sentence that starts with
    /// the path, and ends with what to do.
    BlockedFolder(String),
}

/// Reads the log at a path, as somebody typed it. The status is for entries that the
/// headings above them give none. Nothing is written. The error is safe to print.
pub fn read(
    repo: &Repo,
    config: &Config,
    records: &Records,
    typed: &Path,
    status: Option<&str>,
) -> Result<Log, String> {
    let (path, text) = find(repo, records, typed)?;
    work_out(repo, config, records, path, text, status)
}

/// A document with entries that could become records, and are none yet.
pub struct Source {
    pub path: FilePath,
    /// Each ID once, with the length of its text.
    pub entries: HashMap<String, usize>,
}

impl Source {
    /// Reads a listed file. Nothing if it has no such entry, or can be no log. This is quick,
    /// and leaves it to `read` to find anything else that is wrong with one.
    pub fn read(repo: &Repo, config: &Config, records: &Records, path: &FilePath) -> Option<Self> {
        let (_, text) = open(repo, records, path, path.to_string()).ok()?;
        let is_missing = |id: &str| !records.exists(id);
        Self::new(path.clone(), &text, config.record_types(), is_missing)
    }

    fn new(
        path: FilePath,
        text: &str,
        types: &[RecordType],
        is_missing: impl Fn(&str) -> bool,
    ) -> Option<Self> {
        let all = Split::new(text, types).entries.into_iter();
        let entries = all.filter(|own| is_missing(&own.id)).map(|own| {
            let length = own.body.iter().map(|part| part.range.len()).sum();
            (own.id, length)
        });
        let entries: HashMap<String, usize> = entries.collect();
        (!entries.is_empty()).then_some(Self { path, entries })
    }

    /// Those of some documents that have to become records so that these IDs are known, in
    /// the order in which that is best done. An ID belongs to the document with the most text
    /// for it, because a list of all entries, which has only their titles, must not take the
    /// place of the log. One that has IDs of others comes last for the same reason.
    pub fn choose<'s>(all: &'s [Self], needed: &HashSet<&str>) -> Vec<&'s Self> {
        let mut most: HashMap<&str, (usize, usize)> = HashMap::new();
        for (position, own) in all.iter().enumerate() {
            for (id, &length) in &own.entries {
                let known = most.entry(id).or_insert((length, position));
                if length > known.0 {
                    *known = (length, position);
                }
            }
        }
        let own = all.iter().enumerate().filter_map(|(position, own)| {
            let ids = own.entries.keys().map(String::as_str);
            let (best, others): (Vec<_>, Vec<_>) = ids.partition(|id| most[id].1 == position);
            let is_needed = best.iter().any(|id| needed.contains(id));
            is_needed.then_some((!others.is_empty(), Reverse(best.len()), own))
        });
        let mut own: Vec<_> = own.collect();
        own.sort_by_key(|&(has_others, number, _)| (has_others, number));
        own.into_iter().map(|(.., own)| own).collect()
    }
}

fn work_out(
    repo: &Repo,
    config: &Config,
    records: &Records,
    path: FilePath,
    text: String,
    status: Option<&str>,
) -> Result<Log, String> {
    let types = config.record_types();
    let mut split = Split::new(&text, types);
    if split.entries.is_empty() {
        let unknown =
            |prefixes: &[&str]| foreign::lines_for(repo, config, (&path, &text), prefixes);
        let has_config = config.has_file();
        return Err(explain_no_entries(
            &path, types, &split, has_config, unknown,
        ));
    }

    let taken = files_by_id(records);
    let mut entries = Vec::with_capacity(split.entries.len());
    for entry in std::mem::take(&mut split.entries) {
        // An ID that stands in for a title would only be there twice.
        let title = Some(&*entry.title.text).filter(|&own| own != entry.id);
        let own_type = &types[entry.record_type];
        let path = path_for(own_type, &entry.id, title.unwrap_or_default());
        entries.push((entry, path));
    }
    // The place and the line of the first entry with each ID. One that may be text counts
    // only if there is no other.
    let doubtful = split.underlined.iter().filter(|own| own.is_entry);
    let doubtful: HashSet<usize> = doubtful.map(|own| own.range.start).collect();
    let is_doubtful = |entry: &Entry| doubtful.contains(&entry.range.start);
    let (last, first): (Vec<_>, Vec<_>) = entries
        .iter()
        .map(|(own, _)| own)
        .partition(|own| is_doubtful(own));
    let mut firsts = HashMap::new();
    for entry in first.into_iter().chain(last) {
        let own = (entry.range.start, entry.lines.0);
        firsts.entry(entry.id.clone()).or_insert(own);
    }
    let is_first = |entry: &Entry| firsts[&entry.id].0 == entry.range.start;
    // Links to entries lead to the record that has the ID, or that the first one becomes.
    let by_id = entries.iter().filter(|(entry, _)| is_first(entry));
    let by_id = by_id.map(|(entry, path)| (entry.id.as_str(), path));
    let by_id = by_id.chain(taken.iter().map(|(&id, files)| (id, files[0])));
    let mover = Mover::new(&path, &text, by_id);

    // One that became a record before needs nothing.
    let (imported, mut entries): (Vec<_>, Vec<_>) = entries.into_iter().partition(|(entry, _)| {
        let files = taken.get(&*entry.id).map(Vec::as_slice);
        is_first(entry) && matches!(files, Some(&[file]) if is_text_of(repo, file, entry, &mover))
    });
    let imported: Vec<_> = imported.into_iter().map(|(entry, _)| entry.id).collect();
    let is_imported: HashSet<&str> = imported.iter().map(String::as_str).collect();
    let left: HashSet<usize> = entries.iter().map(|(own, _)| own.range.start).collect();
    let is_left = |own: &Underlined| !own.is_entry || left.contains(&own.range.start);
    split.underlined.retain(is_left);
    let doubtful_from = split.doubtful_from();
    let needs_given_status = match status {
        Some(status) => Some(give_status(
            &path,
            types,
            &mut entries,
            status,
            doubtful_from,
        )?),
        None => None,
    };

    let superseded: HashSet<&str> = records
        .all()
        .iter()
        .flat_map(|own| own.supersedes.iter().map(String::as_str))
        .collect();
    let mut drafts = Vec::with_capacity(entries.len());
    for (entry, new_path) in entries {
        let clash = match taken.get(&*entry.id) {
            // That comes first, and may be all that is wrong.
            _ if is_doubtful(&entry) => None,
            Some(files) if !is_imported.contains(&*entry.id) => {
                Some(Clash::Taken(files[0].clone()))
            }
            _ if !is_first(&entry) => Some(Clash::Repeated(firsts[&entry.id].1)),
            _ => explain_blocked(repo, &new_path),
        };
        let moved = mover.move_to(&entry, &new_path);
        let line_end = mover.line_end_for(&moved.text);
        let contents = contents(&entry, &types[entry.record_type], &moved.text, line_end)?;
        let is_superseded = entry.status.as_deref() == Some(SUPERSEDED);
        drafts.push(Draft {
            tokens: tokens::estimate(contents.as_bytes()),
            limit: measure::limit_for_new_record(config, &new_path),
            allowed: config.baseline().and_then(|own| own.tokens_for(&new_path)),
            is_outgrown: measure::outgrows_baseline(config, &new_path, &contents),
            lacks_successor: is_superseded && !superseded.contains(entry.id.as_str()),
            path: new_path,
            contents,
            moved,
            clash,
            entry,
        });
    }
    let paths: Vec<_> = drafts.iter().map(|own| own.path.as_ref()).collect();
    let ignored = repo.are_ignored(&paths).into_iter().zip(&drafts);
    let ignored = ignored.filter(|(is_ignored, _)| *is_ignored);
    let ignored: Vec<_> = ignored.map(|(_, own)| own.path.clone()).collect();
    let is_ignored: HashSet<_> = ignored.iter().collect();
    for own in &mut drafts {
        // An import wrote it before, or somebody else did.
        if matches!(own.clash, Some(Clash::Exists)) && is_ignored.contains(&own.path) {
            own.clash = Some(Clash::Unseen);
        }
    }
    split.strays.retain(|own| !taken.contains_key(&*own.id));
    let left_out = records.explain_left_out();
    let gaps = left_out
        .into_iter()
        .chain(layout::explain_git_warnings(repo))
        .collect();
    drop(mover);
    Ok(Log {
        path,
        text,
        types: types.to_vec(),
        drafts,
        imported,
        split,
        has_baseline: config.baseline().is_some(),
        has_config: config.has_file(),
        has_table: config.record_limit().is_some(),
        ignored,
        needs_given_status,
        gaps,
    })
}

/// Gives this status to every entry that has none, and says whether there is one. From a
/// place on, something else may be wrong with those for which it is not right. The error is
/// safe to print.
fn give_status(
    log: &FilePath,
    types: &[RecordType],
    entries: &mut [(Entry, FilePath)],
    status: &str,
    doubtful_from: usize,
) -> Result<bool, String> {
    let (lacking, level) = without_status(types, entries.iter().map(|(own, _)| own));
    let entries = entries.iter_mut().map(|(own, _)| own);
    for entry in entries.filter(|own| own.status.is_none()) {
        let own_type = &types[entry.record_type];
        if own_type.group_of(status).is_none() {
            if entry.range.start >= doubtful_from {
                continue;
            }
            return Err(format!(
                "{log}:{}: the headings give {} no status, and {}",
                entry.lines.0,
                excerpt(&entry.id),
                // What is right for this type alone may be wrong for the next.
                if lacking.len() == 1 {
                    not_a_status(own_type, status)
                } else {
                    format!(
                        "`{}` is not a status of the type `{}`. {}",
                        excerpt(status),
                        own_type.name,
                        how_to_give_a_status(&lacking, level)
                    )
                }
            ));
        }
        entry.status = Some(status.to_owned());
    }
    Ok(!lacking.is_empty())
}

/// Whether a file with the ID of an entry has the text that the entry would get there, or
/// got from an older version, whatever its fields say: somebody may have added `paths`, or
/// changed the status. Git may have changed the ends of the lines. Where there is no text,
/// only the title can tell.
fn is_text_of(repo: &Repo, file: &FilePath, entry: &Entry, mover: &Mover) -> bool {
    let contents = repo.read(file).ok();
    let Some(contents) = contents.and_then(|own| String::from_utf8(own).ok()) else {
        return false;
    };
    let Some(document) = frontmatter::split(&contents) else {
        return false;
    };
    let plain = |text: &str| {
        let text = text.replace("\r\n", "\n");
        // A carriage return alone at the end got a new line after it.
        text.trim_matches(['\n', '\r']).to_owned()
    };
    let text = plain(document.body());
    let moved = mover.move_to(entry, file);
    let mut own = iter::once(moved.text).chain(moved.older);
    let is_same = own.any(|own| plain(&own) == text);
    let has_title = || {
        let fields = document.fields().unwrap_or_default();
        let mut titles = fields.iter().filter(|own| own.name == "title");
        titles.any(|own| own.node.texts().eq([entry.title.text.as_str()]))
    };
    is_same && (!text.is_empty() || has_title())
}

/// Finds out why there can be no new file at a path.
fn explain_blocked(repo: &Repo, path: &FilePath) -> Option<Clash> {
    if let Some(reason) = repo.explain_folder(path) {
        return Some(Clash::BlockedFolder(reason));
    }
    match repo.locate(path) {
        Err(ReadError::Missing) => None,
        Err(error) => Some(Clash::Blocked(error.explain().0)),
        Ok(_) => Some(Clash::Exists),
    }
}

/// Finds the log that a path leads to, and reads its text.
fn find(repo: &Repo, records: &Records, typed: &Path) -> Result<(FilePath, String), String> {
    let shown = excerpt(&typed.to_string_lossy());
    let asked = repo.find_asked(typed).map_err(|error| error.to_string())?;
    let Some(asked) = asked else {
        return Err(format!(
            "{shown} is not in this repository. Copy the log into it first."
        ));
    };
    if !asked.exists {
        return Err(if repo.left_out().contains(&asked.path) {
            format!(
                "{shown} was left out by a sparse checkout. `git sparse-checkout add <folder>` \
                 gets it."
            )
        } else {
            asked.explain_absence(typed, "the log")
        });
    }
    if asked.is_folder {
        return Err(format!(
            "{shown} is a folder. Name one Markdown file in it that has many entries."
        ));
    }
    open(
        repo,
        records,
        asked.real.as_ref().unwrap_or(&asked.path),
        shown,
    )
}

/// Reads the text of the log at a path from the top, if it can be one. The errors name it
/// by a text that is safe to print.
fn open(
    repo: &Repo,
    records: &Records,
    own: &FilePath,
    shown: String,
) -> Result<(FilePath, String), String> {
    if repo.nested_around(own).is_some() {
        return Err(format!(
            "{shown} is in another repository inside this one. Run this command there."
        ));
    }
    if !own.is_markdown() {
        return Err(format!(
            "{shown} is not a Markdown file. If its text is Markdown, give it a name that ends in \
             `.md`."
        ));
    }
    if records.ids_in(own).is_some() {
        return Err(format!(
            "{shown} is one record already, or has the name of one, so there is nothing to split. \
             Name a log with many entries. If this is one, give it a name that does not start with \
             an ID."
        ));
    }
    let (path, contents) = repo.locate_and_read(own).map_err(|error| {
        let (reason, next_step) = error.explain();
        // For a log, which nobody can shorten without losing text.
        let next_step = match error {
            ReadError::TooLarge { .. } => "Split it into several files, and import each.",
            _ => next_step,
        };
        format!("{shown} cannot be read: {reason}. {next_step}")
    })?;
    if tokens::is_binary(&contents) {
        return Err(format!(
            "{shown} is not text, or is in UTF-16. Save it as UTF-8."
        ));
    }
    let text = String::from_utf8(contents).map_err(|error| {
        let valid = &error.as_bytes()[..error.utf8_error().valid_up_to()];
        let line = valid.iter().filter(|&&byte| byte == b'\n').count() + 1;
        format!("line {line} of {shown} is not valid UTF-8. Save the file as UTF-8.")
    })?;
    Ok((path, text))
}

/// The types of the entries that have no status, in the order of the config, and the
/// deepest level at which a heading above any of them can give it one.
fn without_status<'t, 'e>(
    types: &'t [RecordType],
    entries: impl Iterator<Item = &'e Entry>,
) -> (Vec<&'t RecordType>, u8) {
    let mut lacks = vec![false; types.len()];
    let mut level = u8::MAX;
    for entry in entries.filter(|own| own.status.is_none()) {
        lacks[entry.record_type] = true;
        level = level.min(entry.section_level);
    }
    let types = types.iter().zip(lacks);
    let types = types.filter_map(|(own, lacks)| lacks.then_some(own));
    (types.collect(), level)
}

/// Every listed Markdown file that can be a log, with its text. One whose IDs are only
/// examples cannot.
fn documents(repo: &Repo, records: &Records) -> impl Iterator<Item = (FilePath, String)> {
    let all = repo.files().iter().filter(|own| own.is_markdown());
    let all = all.filter(|own| !records.is_set_apart(own) && records.ids_in(own).is_none());
    let all = all.filter(|own| !records.ignores_ids_in(own));
    all.filter_map(|path| {
        let (real, contents) = repo.locate_and_read(path).ok()?;
        // One with two names is read once.
        let is_text = real == *path && !tokens::is_binary(&contents);
        let text = String::from_utf8(contents).ok().filter(|_| is_text)?;
        Some((real, text))
    })
}

/// The command for a log, which people paste into a shell.
pub fn import_command(path: &FilePath) -> String {
    let path = path.to_string();
    let is_plain = |letter: char| letter.is_alphanumeric() || "-_./".contains(letter);
    if path.chars().all(is_plain) && !path.starts_with('-') {
        format!("loadline import {path}")
    } else if !path.contains(['"', '$', '`', '\\', '!', '%']) && !path.starts_with('-') {
        format!("loadline import \"{path}\"")
    } else {
        format!("loadline import, with the path of {path}")
    }
}

/// The files with each ID, whether or not they can be read as records.
fn files_by_id(records: &Records) -> HashMap<&str, Vec<&FilePath>> {
    let others = records.unreadable().iter().chain(records.doubtful());
    let others = others.filter_map(|own| Some((own.id.as_deref()?, &own.file)));
    let usable = records.all().iter().map(|own| (own.id.as_str(), &own.file));
    let mut files: HashMap<_, Vec<_>> = HashMap::new();
    for (id, file) in usable.chain(others) {
        files.entry(id).or_default().push(file);
    }
    files
}

/// The file that an entry would become, with this text, and with this at the end of the
/// other lines. Until it has a status, it gets the longest one of its type, so that the
/// size is never too low.
fn contents(
    entry: &Entry,
    own_type: &RecordType,
    text: &str,
    line_end: &str,
) -> Result<String, String> {
    let all = own_type.statuses.iter().map(|(_, own)| own.as_str());
    let longest = all.max_by_key(|own| own.len()).unwrap_or_default();
    let mut fields = vec![
        ("id", Content::Text(&entry.id)),
        ("title", Content::Text(&entry.title.text)),
        (
            "status",
            Content::Text(entry.status.as_deref().unwrap_or(longest)),
        ),
    ];
    let date = entry.date.as_deref();
    fields.extend(date.map(|date| ("date", Content::Date(date))));
    frontmatter::write_exactly(&fields, text, line_end).map_err(|name| {
        format!(
            "the {name} of {} has something that YAML cannot hold, such as an unusual character. \
             Write it without that.",
            entry.id
        )
    })
}

/// Says what an entry looks like, and what comes closest to one here. `lines_for` gives what
/// the config needs for some prefixes.
fn explain_no_entries(
    path: &FilePath,
    types: &[RecordType],
    split: &Split,
    has_config: bool,
    lines_for: impl Fn(&[&str]) -> Option<String>,
) -> String {
    let prefix = |at: usize| types.get(at).map_or("D", |own| own.prefix.as_str());
    let refused = split.rest.iter().find_map(|own| match &own.kind {
        split::RestKind::Refused(reason) => Some(format!(" On line {}, {reason}.", own.lines.0)),
        _ => None,
    });
    let unknown = explain_unknown(split, has_config, lines_for);
    let short = split.short.iter().max_by_key(|(_, own)| own.number);
    // One alone is more likely something like `UTF-8`.
    let short = short.filter(|(_, own)| own.number > 1);
    let short = short.map(|(prefix, Unknown { id, line, .. })| {
        let number = id.split('-').next_back().unwrap_or_default();
        format!(
            " Line {line} starts with {}, but an ID has {FEWEST_DIGITS} or more digits. If these \
             are entries, write them as `{}` in the log and wherever something cites them, which \
             `git grep --untracked -nwE \"{prefix}-[0-9]{{1,{}}}\"` finds. Then run this again.",
            excerpt(id),
            with_digits(prefix, number),
            FEWEST_DIGITS - 1
        )
    });
    // The first of those that are most like an entry.
    let stray = split.strays.iter().min_by_key(|own| Reverse(own.likeness));
    let stray = stray.map(
        |Stray {
             id, line, place, ..
         }| format!(" Line {line} has {}, but {place}.", excerpt(id)),
    );
    format!(
        "{path} has no entries that could become records. An entry is a heading such as `### \
         {}-012. Title`, with its text below, or an item of a list such as `- **{}-073. Title.** \
         Text`. The prefixes are {}.{}",
        prefix(0),
        prefix(types.len().saturating_sub(1)),
        list_at_most(MOST_PREFIXES, types, |own| format!(
            "{} ({})",
            own.prefix, own.name
        )),
        refused.or(unknown).or(short).or(stray).unwrap_or_default()
    )
}

/// Names the prefix that comes most often of those that no type has, with what to add to the
/// config for all that may be those of entries.
fn explain_unknown(
    split: &Split,
    has_config: bool,
    lines_for: impl Fn(&[&str]) -> Option<String>,
) -> Option<String> {
    let mut all: Vec<_> = split.unknown.iter().collect();
    all.sort_by_key(|(_, own)| Reverse(own.number));
    let (prefix, Unknown { id, line, .. }) = *all.first()?;
    let start = format!(
        " Line {line} starts with {}, but no type of record has the prefix `{prefix}`. If these \
         are entries,",
        excerpt(id)
    );
    // One alone is more likely something like `RFC-2119`, unless it is the only one.
    let several = all.iter().skip(1).filter(|(_, own)| own.number > 1);
    let mut prefixes = vec![prefix.as_str()];
    prefixes.extend(several.map(|(own, _)| own.as_str()).take(MOST_PREFIXES - 1));
    let Some(lines) = lines_for(&prefixes) else {
        return Some(format!(
            "{start} give a type in {CONFIG_FILE} the setting `prefix = \"{prefix}\"`, and run \
             this again."
        ));
    };
    let lines = if has_config {
        format!("add these lines at the end of {CONFIG_FILE}, and run this again:\n\n{lines}")
    } else {
        format!(
            "create {CONFIG_FILE} at the top of the repository with this text, and run this \
             again:\n\nversion = 1\n\n{lines}"
        )
    };
    Some(format!("{start} {}", indented(&lines)))
}

/// Puts spaces before every line but the first that is not empty.
fn indented(text: &str) -> String {
    let mut found = String::new();
    for (index, line) in text.trim_end().lines().enumerate() {
        if index > 0 {
            found.push('\n');
        }
        if index > 0 && !line.is_empty() {
            found.push_str("     ");
        }
        found.push_str(line);
    }
    found
}

#[cfg(test)]
#[path = "../tests/common/logs.rs"]
mod own_logs;

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever the log looks like, each entry becomes a record that reads back as it
    /// was shown, title, status, date and size. Those of this repository are written again
    /// from its records (D-046), so they have to become the same ones.
    #[test]
    fn every_entry_makes_a_valid_record() {
        let top = Path::new(env!("CARGO_MANIFEST_DIR"));
        let own = own_logs::FOLDERS.map(|name| (name, own_logs::records(top, name)));
        let titles = [
            "a: b #1",
            "'a' \"b\"",
            "true",
            "2026",
            "- x",
            "`a` \\ b",
            "[a](b.md)",
            "",
            "\u{1b}",
            "\u{a0}",
            "\u{fffe}x",
            "@a",
            "%",
            "*",
            "---",
            "...",
            "é \u{2013} ü",
            "a\u{85}b",
            "\u{feff}a",
        ];
        let headings = titles.iter().enumerate().map(|(number, title)| {
            format!("### D-1{number:02}. {title}\n\n---\nid: x\n---\nDate: 2026-12-24\n\n")
        });
        let items = titles
            .iter()
            .enumerate()
            .map(|(number, title)| format!("- **E-1{number:02}. {title}.** Text\n\n      code\n"));
        let hostile = headings.chain(items).collect::<String>();
        let logs = own
            .iter()
            .map(|(name, records)| (own_logs::log(name, records), Some((name, records))));
        let hostile = [hostile.replace('\n', "\r\n"), hostile];
        for (log, source) in logs.chain(hostile.map(|own| (own, None))) {
            let folder = tempfile::tempdir().unwrap();
            std::fs::create_dir(folder.path().join("docs")).unwrap();
            std::fs::write(folder.path().join("docs/log.md"), &log).unwrap();
            let repo = Repo::with_files(folder.path(), &["docs/log.md"]);
            let config = Config::load(&repo).unwrap();
            let mut split = Split::new(&log, config.record_types());
            assert!(split.entries.len() >= 5);
            let log_path = FilePath::from_the_top(Path::new("docs/log.md"));
            let mover = Mover::new(&log_path, &log, std::iter::empty());
            for entry in &mut split.entries {
                let own_type = &config.record_types()[entry.record_type];
                entry.status.get_or_insert("open".to_owned());
                let path = path_for(own_type, &entry.id, &entry.title.text);
                let body = mover.move_to(entry, &path).text;
                let text = contents(entry, own_type, &body, "\n").unwrap();
                let full = folder.path().join(path.as_ref());
                std::fs::create_dir_all(full.parent().unwrap()).unwrap();
                std::fs::write(&full, &text).unwrap();
                let repo = Repo::with_files(folder.path(), &[&path.exact()]);
                let records = Records::load(&repo, &config);
                let [record] = records.all() else {
                    panic!("{text:?} is not a record");
                };
                assert_eq!(record.id, entry.id);
                assert_eq!(record.title, entry.title.text);
                assert_eq!(Some(&record.status), entry.status.as_ref());
                assert_eq!(record.date, entry.date);
                let tokens = tokens::estimate(text.as_bytes());
                assert_eq!(records.tokens(&path), Some(tokens));
                assert!(records.unreadable().is_empty());
            }
            if let Some((name, before)) = source {
                let after = own_logs::records(folder.path(), name);
                own_logs::assert_same(name, before, &after, "open");
            }
        }
    }
}
