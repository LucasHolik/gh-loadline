//! Reads a Markdown log, such as a list of decisions, and works out which records it
//! would become. Its child `logs/preview.rs` describes them to a person.

mod label;
mod preview;
mod split;

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::config::{Config, DEFAULT_RECORD_LIMIT, RecordType};
use crate::frontmatter::{self, Content};
use crate::layout;
use crate::new::{not_a_status, path_for};
use crate::records::{Records, SUPERSEDED};
use crate::repo::{FilePath, ReadError, Repo};
use crate::text::{excerpt, list_at_most};
use crate::tokens;

use preview::how_to_give_a_status;
use split::{Entry, Split, Stray, Unknown};

/// The most prefixes that a message lists.
const MOST_PREFIXES: usize = 10;

/// A log with the records that it would become.
pub struct Log {
    /// Its real path, after symlinks.
    path: FilePath,
    text: String,
    types: Vec<RecordType>,
    drafts: Vec<Draft>,
    /// What the text has besides. The entries of this are in `drafts`.
    split: Split,
    /// The limit in tokens for a record.
    limit: usize,
    /// Whether a status was given that no entry needs.
    has_unused_status: bool,
    /// Records that may be missing from what this was compared with. Each is a sentence
    /// that is safe to print.
    gaps: Vec<String>,
}

/// An entry, with the record that it would become.
struct Draft {
    entry: Entry,
    path: FilePath,
    /// The size of the file.
    tokens: usize,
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
    let types = config.record_types();
    let mut split = Split::new(&text, types);
    if split.entries.is_empty() {
        return Err(explain_no_entries(&path, types, &split));
    }

    let mut has_unused_status = false;
    if let Some(status) = status {
        let (lacking, level) = without_status(types, split.entries.iter());
        has_unused_status = lacking.is_empty();
        for entry in split.entries.iter_mut().filter(|own| own.status.is_none()) {
            let own_type = &types[entry.record_type];
            if own_type.group_of(status).is_none() {
                return Err(format!(
                    "{path}:{}: the headings give {} no status, and {}",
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
    }

    let taken = files_by_id(records);
    let superseded: HashSet<&str> = records
        .all()
        .iter()
        .flat_map(|own| own.supersedes.iter().map(String::as_str))
        .collect();
    let mut first_lines = HashMap::new();
    let mut drafts = Vec::with_capacity(split.entries.len());
    for entry in std::mem::take(&mut split.entries) {
        let own_type = &types[entry.record_type];
        // An ID that stands in for a title would only be there twice.
        let title = Some(&*entry.title.text).filter(|&own| own != entry.id);
        let path = path_for(own_type, &entry.id, title.unwrap_or_default());
        let first = *first_lines.entry(entry.id.clone()).or_insert(entry.lines.0);
        let clash = if let Some(&file) = taken.get(entry.id.as_str()) {
            Some(Clash::Taken(file.clone()))
        } else if first != entry.lines.0 {
            Some(Clash::Repeated(first))
        } else {
            match repo.locate(&path) {
                Err(ReadError::Missing) => None,
                Err(error) => Some(Clash::Blocked(error.explain().0)),
                Ok(_) => Some(Clash::Blocked("it exists already".to_owned())),
            }
        };
        let is_superseded = entry.status.as_deref() == Some(SUPERSEDED);
        drafts.push(Draft {
            tokens: tokens::estimate(contents(&entry, own_type, &text)?.as_bytes()),
            path,
            clash,
            lacks_successor: is_superseded && !superseded.contains(entry.id.as_str()),
            entry,
        });
    }
    split.strays.retain(|own| !taken.contains_key(&*own.id));
    let left_out = records.explain_left_out();
    Ok(Log {
        path,
        text,
        types: types.to_vec(),
        drafts,
        split,
        limit: config.record_limit().unwrap_or(DEFAULT_RECORD_LIMIT),
        has_unused_status,
        gaps: left_out
            .into_iter()
            .chain(layout::explain_git_warnings(repo))
            .collect(),
    })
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
            format!("{shown} does not exist. Write the path of the log from the current folder.")
        });
    }
    if asked.is_folder {
        return Err(format!(
            "{shown} is a folder. Name one Markdown file in it that has many entries."
        ));
    }
    let own = asked.real.as_ref().unwrap_or(&asked.path);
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
    let (path, contents) = repo.locate_and_read(&asked.path).map_err(|error| {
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

/// The first file with each ID, whether or not it can be read as a record.
fn files_by_id(records: &Records) -> HashMap<&str, &FilePath> {
    let others = records.unreadable().iter().chain(records.doubtful());
    let others = others.filter_map(|own| Some((own.id.as_deref()?, &own.file)));
    let usable = records.all().iter().map(|own| (own.id.as_str(), &own.file));
    let mut files = HashMap::new();
    for (id, file) in usable.chain(others) {
        files.entry(id).or_insert(file);
    }
    files
}

/// The file that an entry would become. Until it has a status, it gets the longest one
/// of its type, so that the size is never too low.
fn contents(entry: &Entry, own_type: &RecordType, log: &str) -> Result<String, String> {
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
    let mut body = String::new();
    for part in &entry.body {
        body.push_str(&part.before);
        body.push_str(&log[part.range.clone()]);
    }
    frontmatter::write(&fields, &body).map_err(|name| {
        format!(
            "the {name} of {} has something that YAML cannot hold, such as an unusual character. \
             Write it without that.",
            entry.id
        )
    })
}

/// Says what an entry looks like, and what comes closest to one here.
fn explain_no_entries(path: &FilePath, types: &[RecordType], split: &Split) -> String {
    let prefix = |at: usize| types.get(at).map_or("D", |own| own.prefix.as_str());
    let refused = split.rest.iter().find_map(|own| match &own.kind {
        split::RestKind::Refused(reason) => Some(format!(" On line {}, {reason}.", own.lines.0)),
        _ => None,
    });
    let unknown = split.unknown.iter().max_by_key(|(_, own)| own.number);
    let unknown = unknown.map(|(prefix, Unknown { id, line, .. })| {
        format!(
            " Line {line} starts with {}, but no type of record has the prefix `{prefix}`. If \
             these are entries, set `prefix = \"{prefix}\"` for a type in loadline.toml, below a \
             line such as `[records.decision]`.",
            excerpt(id)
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
        refused.or(unknown).or(stray).unwrap_or_default()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whatever the log looks like, each entry becomes a record that reads back as it
    /// was shown, title, status, date and size.
    #[test]
    fn every_entry_makes_a_valid_record() {
        let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("docs");
        let own = |name| std::fs::read_to_string(docs.join(name)).unwrap();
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
        for log in [
            own("decisions.md"),
            own("bugs.md"),
            own("edge_cases.md"),
            hostile.replace('\n', "\r\n"),
            hostile,
        ] {
            let folder = tempfile::tempdir().unwrap();
            std::fs::write(folder.path().join("log.md"), &log).unwrap();
            let repo = Repo::with_files(folder.path(), &["log.md"]);
            let config = Config::load(&repo).unwrap();
            let mut split = Split::new(&log, config.record_types());
            assert!(split.entries.len() >= 5);
            for entry in &mut split.entries {
                let own_type = &config.record_types()[entry.record_type];
                entry.status.get_or_insert("open".to_owned());
                let text = contents(entry, own_type, &log).unwrap();
                let path = path_for(own_type, &entry.id, &entry.title.text);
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
        }
    }
}
