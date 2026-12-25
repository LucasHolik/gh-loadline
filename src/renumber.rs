//! The `renumber` command: gives a record another ID if two have the same one, and
//! lists what mentions the old ID. It changes none of that, because nobody but the
//! authors can tell which of the two records each means.

use std::collections::HashSet;
use std::fmt::Write;
use std::ops::Range;
use std::path::Path;

use crate::check;
use crate::citations::Citations;
use crate::config::Config;
use crate::findings::{Finding, Kind};
use crate::frontmatter;
use crate::links::{Target as Leads, Targets};
use crate::markdown::{Link, Markdown, holds};
use crate::next_id::{self, digits_at_start};
use crate::records::{Record, Records};
use crate::repo::{Change, FilePath, ReadError, Repo};
use crate::text::{Lines, count, excerpt, list_at_most, list_in_words};
use crate::tokens;
use crate::writing::{self, Target, Written};

/// The most places that a list names.
const MOST_LISTED: usize = 30;

/// Gives the record in a file, as somebody typed it, the next free ID, and lists
/// what to review. The error is safe to print, and then nothing was changed unless
/// it says otherwise.
pub fn renumber(
    repo: &Repo,
    config: &Config,
    records: &Records,
    typed: &Path,
) -> Result<Written, String> {
    let record = find_record(repo, config, records, typed)?;
    let (id, old_path) = (record.id.as_str(), &record.file);
    let name = rest_of_name(config, record)?;
    let unreadable = records.unreadable().iter().chain(records.doubtful());
    let mut twins = unreadable.filter(|own| own.id.as_deref() == Some(id));
    let is_only_one = records.with_id(id).all(|own| own.file == *old_path);
    if is_only_one && twins.next().is_none() {
        return Err(format!(
            "{old_path} is the only record with the ID {id}, so it can keep it. With another ID, \
             everything that cites {id} would lead nowhere. Nothing was changed."
        ));
    }

    let old = writing::read(repo, old_path)?;
    let prefix = id.split('-').next().unwrap_or_default();
    let mut types = config.record_types().iter();
    let own_type = types
        .find(|own| own.prefix == prefix)
        .ok_or_else(|| format!("no type of record has IDs like {id}."))?;
    let next = next_id::find(repo, records, own_type)?;
    let new_path = old_path
        .as_ref()
        .with_file_name(format!("{}{name}", next.id));
    let new_path = FilePath::from_the_top(&new_path);
    let new = frontmatter::replace_text(&old, "id", &next.id).ok_or_else(|| {
        format!(
            "the ID in {old_path} cannot be changed without changing anything else. Write it as \
             `id: {id}` on a line of its own, then try again."
        )
    })?;

    let mentions = Mentions::find(repo, config, records, record, &new, &new_path);
    let exact_places = |path: &str, line: usize| {
        let mut dead = mentions.dead.iter();
        dead.any(|own| own.line == Some(line) && own.path.exact() == path)
    };
    let is_known = |finding: &Finding| {
        let place = finding.path().zip(finding.line());
        finding.kind() == Kind::LinkBroken
            && place.is_some_and(|(path, line)| exact_places(path, line))
    };
    let target = Target {
        id: &next.id,
        path: &new_path,
        old_path: Some(old_path),
    };
    let change = Change::Rename {
        from: old_path,
        to: &new_path,
        old: &old,
        new: &new,
    };
    let before = check::run(repo, config, records, false);
    let found = writing::write(repo, &before, &target, &[change], is_known)?;

    let mut notes: Vec<_> = next
        .follows
        .iter()
        .map(|own| own.explain(&before))
        .collect();
    notes.extend(next.notes);
    notes.extend(mentions.explain_unsearched());
    notes.extend(found);
    Ok(Written {
        output: mentions.describe(id, &next.id, old_path, &new_path),
        notes,
        is_changed: true,
    })
}

/// Finds the record that a path leads to.
fn find_record<'r>(
    repo: &Repo,
    config: &Config,
    records: &'r Records,
    typed: &Path,
) -> Result<&'r Record, String> {
    let text = typed.to_string_lossy();
    let shown = excerpt(&text);
    let with_id: Vec<_> = records.with_id(&text).collect();
    if !with_id.is_empty() {
        return Err(format!(
            "{shown} is an ID, but `loadline renumber` needs the file, because several may have \
             that ID. Choose from {}.",
            list_in_words(&with_id, |own| own.file.to_string())
        ));
    }
    let asked = repo.find_asked(typed).map_err(|error| error.to_string())?;
    let Some(asked) = asked else {
        return Err(format!("{shown} is not in this repository."));
    };
    if !asked.exists {
        return Err(format!(
            "{shown} does not exist. Write the path of the record from the current folder."
        ));
    }
    let is_asked = |file: &FilePath| *file == asked.path || asked.real.as_ref() == Some(file);
    if let Some(record) = records.all().iter().find(|own| is_asked(&own.file)) {
        return Ok(record);
    }
    let mut unreadable = records.unreadable().iter().chain(records.doubtful());
    if let Some(own) = unreadable.find(|own| is_asked(&own.file)) {
        return Err(format!(
            "{} cannot be given another ID until it can be read as a record. {}",
            own.file,
            own.problem.explain()
        ));
    }
    if !asked.is_folder && repo.files().binary_search(&asked.path).is_err() {
        return Err(format!(
            "Git does not list {shown}, so Loadline cannot use it as a record. It may be ignored \
             or in another repository."
        ));
    }
    Err(format!(
        "{shown} is not a record. Records are Markdown files with frontmatter in {}.",
        list_at_most(10, config.record_types(), |own| excerpt(&own.folder))
    ))
}

/// What follows the ID in the name of a record. A name without the ID is kept whole.
/// If it has another ID, that may be the right one, so this is an error.
fn rest_of_name(config: &Config, record: &Record) -> Result<String, String> {
    let (id, path) = (&record.id, &record.file);
    let name = path.as_ref().file_name().and_then(|name| name.to_str());
    let Some(name) = name else {
        return Err(format!(
            "the name of {path} is not valid Unicode. Rename it first."
        ));
    };
    let (prefix, digits) = id.split_once('-').unwrap_or_default();
    for own_type in config.record_types() {
        let Some(own) = digits_at_start(name, &own_type.prefix) else {
            continue;
        };
        let is_same = own_type.prefix == prefix
            && own.trim_start_matches('0') == digits.trim_start_matches('0');
        if !is_same {
            return Err(format!(
                "the name of {path} starts with {}-{own}, but its `id` is {id}. Correct whichever \
                 is wrong. If another record still has the same ID, try again.",
                own_type.prefix
            ));
        }
        let rest = &name[prefix.len() + 1 + own.len()..];
        if rest.starts_with(['-', '.']) {
            return Ok(rest.to_owned());
        }
        let rest = rest.trim_start_matches(|letter: char| !letter.is_alphanumeric());
        return Ok(format!("-{rest}"));
    }
    let start = name.get(..id.len());
    let has_id = start.is_some_and(|start| start.eq_ignore_ascii_case(id))
        && name[id.len()..].starts_with(['-', '.']);
    Ok(if has_id {
        name[id.len()..].to_owned()
    } else {
        format!("-{name}")
    })
}

/// A line of a file, or a file that is a symlink.
#[derive(PartialEq)]
struct Place {
    path: FilePath,
    line: Option<usize>,
}

/// What mentions a record that is about to get another ID and name.
#[derive(Default)]
struct Mentions {
    /// Places with the old path or name of its file, which leads nowhere from then on.
    dead: Vec<Place>,
    /// All others with the old ID, which may mean either record.
    unclear: Vec<Place>,
    /// Files that could not be searched.
    unsearched: Vec<FilePath>,
    /// How many files a sparse checkout left out, which are not searched either.
    left_out: usize,
}

impl Mentions {
    /// Searches every file as it will be after the change, given the new contents of
    /// the record.
    fn find(
        repo: &Repo,
        config: &Config,
        records: &Records,
        record: &Record,
        new: &[u8],
        new_path: &FilePath,
    ) -> Self {
        let old_path = &record.file;
        let prefixes = config.record_types().iter().map(|own| own.prefix.clone());
        let prefixes: HashSet<_> = prefixes.collect();
        let citations = Citations::with_prefixes(records, &prefixes);
        let targets = Targets::new(repo);
        let name = Name::new(repo, old_path);
        let unreadable = records.unreadable().iter().chain(records.doubtful());
        let unreadable = unreadable.filter(|own| own.id.as_deref() == Some(&*record.id));
        let others = records.with_id(&record.id).map(|own| &own.file);
        let others = others.chain(unreadable.map(|own| &own.file));
        let others: Vec<_> = others
            .filter(|&file| file != old_path)
            .map(|file| Name::new(repo, file))
            .collect();
        let mut seen = HashSet::new();
        let mut found = Self {
            left_out: repo.left_out().len(),
            ..Self::default()
        };
        for path in repo.files() {
            let (real, contents) = match repo.locate_and_read(path) {
                Ok(read) => read,
                Err(
                    ReadError::Io(_)
                    | ReadError::TooLarge {
                        is_binary: false, ..
                    },
                ) => {
                    found.unsearched.push(path.clone());
                    continue;
                }
                // There is no text here to search.
                Err(_) => continue,
            };
            let is_link = real != *path;
            if is_link && real == *old_path {
                found.dead.push(Place {
                    path: path.clone(),
                    line: None,
                });
            }
            // One text is searched once, under its own path if Git lists that.
            let is_listed = || repo.files().binary_search(&real).is_ok();
            if is_link && is_listed() || !seen.insert(real) || tokens::is_binary(&contents) {
                continue;
            }
            let is_record = path == old_path;
            let contents = if is_record { new } else { &contents };
            let text = String::from_utf8_lossy(contents);
            let links = if path.is_markdown() {
                Markdown::parse(&text).links
            } else {
                Vec::new()
            };
            let links: Vec<_> = links
                .into_iter()
                .filter_map(|link| match targets.of_link(path, &link.destination)? {
                    Leads::File(file) => Some((file, link)),
                    _ => None,
                })
                .collect();
            let dead = name.places_in(&links, &text);
            let unclear = citations.places_of(path, &text, &record.id, is_record);
            // What names either file is clear about which record it means.
            let clear = others.iter().flat_map(|own| own.places_in(&links, &text));
            let clear = clear.chain(dead.iter().cloned()).map(|own| own.range);
            let covered = without_overlaps(clear);
            let unclear = unclear.into_iter().filter(|&place| !holds(&covered, place));
            let path = if is_record { new_path } else { path };
            add_lines(&mut found.dead, path, &text, dead.iter().map(|own| own.at));
            if !records.is_set_apart(path) {
                add_lines(&mut found.unclear, path, &text, unclear);
            }
        }
        found
    }

    fn describe(&self, id: &str, new_id: &str, from: &FilePath, to: &FilePath) -> String {
        let mut text = format!("{from} is now {to}");
        let command = |pattern: &str| {
            // People paste this into a shell, to which other characters may matter.
            let is_plain = |letter: char| letter.is_alphanumeric() || "-_.".contains(letter);
            let is_plain = !pattern.starts_with('-') && pattern.chars().all(is_plain);
            is_plain.then(|| format!("`git grep --untracked -nF {pattern}`"))
        };
        if !self.dead.is_empty() {
            let _ = write!(
                text,
                "\n\nThese lead to the old name, where there is nothing now. Change them:"
            );
            let name = from.as_ref().file_name().unwrap_or_default();
            add_list(&mut text, &self.dead, command(&name.to_string_lossy()));
        }
        if self.unclear.is_empty() {
            let else_ = if self.dead.is_empty() { "" } else { " else" };
            let _ = write!(text, "\n\nNothing{else_} cites {id}.");
        } else {
            let _ = write!(
                text,
                "\n\nThese cite {id}, which another record still has. Change those that mean this \
                 one to {new_id}:"
            );
            add_list(&mut text, &self.unclear, command(id));
        }
        text
    }

    fn explain_unsearched(&self) -> Vec<String> {
        let mut notes = Vec::new();
        if !self.unsearched.is_empty() {
            notes.push(format!(
                "warning: {} could not be searched for the old ID: {}.",
                count(self.unsearched.len(), "file"),
                list_in_words(&self.unsearched, FilePath::to_string)
            ));
        }
        if self.left_out > 0 {
            notes.push(format!(
                "note: a sparse checkout left out {}, where the old ID was not searched for.",
                count(self.left_out, "file")
            ));
        }
        notes
    }
}

/// Adds the line of each place, which must be in order.
fn add_lines(
    list: &mut Vec<Place>,
    path: &FilePath,
    text: &str,
    places: impl IntoIterator<Item = usize>,
) {
    let mut lines = Lines::new(text);
    for place in places {
        let place = Place {
            path: path.clone(),
            line: Some(lines.at(place)),
        };
        if list.last() != Some(&place) {
            list.push(place);
        }
    }
}

fn add_list(text: &mut String, places: &[Place], see_all: Option<String>) {
    for Place { path, line } in places.iter().take(MOST_LISTED) {
        let _ = match line {
            Some(line) => write!(text, "\n  {path}:{line}"),
            None => write!(text, "\n  {path}, which is a symlink"),
        };
    }
    if places.len() > MOST_LISTED {
        let more = count(places.len() - MOST_LISTED, "more place");
        let see_all = see_all.map_or(String::new(), |command| format!(". {command} shows all"));
        let _ = write!(text, "\n  and {more}{see_all}");
    }
}

/// The path and name of a file, to find what mentions them.
struct Name {
    path: String,
    /// The name, unless another file has the same one.
    name: Option<String>,
    /// The name of its folder, or nothing at the top.
    folder: String,
}

impl Name {
    fn new(repo: &Repo, path: &FilePath) -> Self {
        let name = |path: &FilePath| path.as_ref().file_name().map(ToOwned::to_owned);
        let own = name(path);
        let folder = path.as_ref().parent().and_then(Path::file_name);
        let same = repo.files().iter().filter(|other| name(other) == own);
        let is_only_one = same.count() == 1;
        Self {
            path: path.exact().into_owned(),
            name: own
                .filter(|_| is_only_one)
                .map(|name| name.to_string_lossy().into_owned()),
            folder: folder.unwrap_or_default().to_string_lossy().into_owned(),
        }
    }

    /// Where a text mentions the file, or links to it, in order.
    /// Every link comes with the file that it leads to.
    fn places_in(&self, links: &[(String, Link)], text: &str) -> Vec<Mention> {
        let is_word = |letter: char| letter.is_alphanumeric() || letter == '_' || letter == '-';
        let mut found = Vec::new();
        let sought = self.name.as_ref().unwrap_or(&self.path);
        for (start, matched) in text.match_indices(sought.as_str()) {
            let end = start + matched.len();
            let (before, after) = (&text[..start], &text[end..]);
            if before.ends_with(is_word) || after.starts_with(is_word) {
                continue;
            }
            // In another folder, it is another file, perhaps of another repository.
            let is_end = |letter: char| !is_word(letter) && letter != '.';
            let folder = before
                .strip_suffix('/')
                .and_then(|before| before.rsplit(is_end).next());
            let is_here = folder.is_none_or(|folder| {
                self.name.is_none() || [&*self.folder, ".", ".."].contains(&folder)
            });
            if is_here {
                found.push(Mention {
                    at: start,
                    range: start..end,
                });
            }
        }
        let own = links.iter().filter(|(file, _)| *file == self.path);
        found.extend(own.map(|(_, link)| Mention {
            at: link.place,
            range: link.range.clone(),
        }));
        found.sort_by_key(|own| own.at);
        found
    }
}

/// Where a text mentions a file.
#[derive(Clone)]
struct Mention {
    /// The place to correct.
    at: usize,
    /// All of it. What this says about the old ID is clear.
    range: Range<usize>,
}

/// The same places, in order and joined where they overlap.
fn without_overlaps(ranges: impl Iterator<Item = Range<usize>>) -> Vec<Range<usize>> {
    let mut ranges: Vec<_> = ranges.collect();
    ranges.sort_by_key(|own| own.start);
    let mut joined: Vec<Range<usize>> = Vec::new();
    for range in ranges {
        match joined.last_mut() {
            Some(last) if range.start < last.end => last.end = last.end.max(range.end),
            _ => joined.push(range),
        }
    }
    joined
}
