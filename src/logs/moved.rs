//! Moves the text of an entry to the folder of its record. Links in it are relative to
//! the log, so they are corrected, and what the entry takes from the rest of the log is
//! added. Everything else stays as it is, byte for byte.

use std::cell::Cell;
use std::collections::hash_map::Entry as Slot;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;

use super::split::Entry;
use crate::frontmatter::line_end;
use crate::links::{self, Place};
use crate::markdown::{Definition, Definitions, Links, Source, Use};
use crate::repo::FilePath;

/// The most bytes of definitions that all records together get. A log with one very long
/// definition and thousands of entries that use it would otherwise fill the disk.
const MOST_ADDED: usize = 50_000_000;

/// A log, from which entries are taken.
pub struct Mover<'l> {
    log: &'l FilePath,
    text: &'l str,
    line_end: &'static str,
    links: Links,
    definitions: Definitions<'l>,
    /// The files of the records that entries become, or are already, by their IDs in
    /// lower case.
    records: HashMap<String, FilePath>,
    /// How many bytes of definitions may still be added.
    left: Cell<usize>,
}

/// The text of an entry in the folder of its record.
pub struct Moved {
    pub text: String,
    /// Where links lead, as they were written for the log and for the record, without
    /// Markdown's own escapes.
    pub corrected: Vec<(String, String)>,
    /// What somebody has to know about the links, each once, with the link or its label.
    pub notes: Vec<(Note, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Note {
    /// The link still leads to the log, so it breaks when the log goes.
    LeadsToLog,
    /// What defines the label is elsewhere in the log, and was added to the record.
    Added,
    /// The log defines the label twice, and only the first counts there. In the record,
    /// its own does, which leads elsewhere.
    OwnDefinition,
    /// The footnote is elsewhere in the log.
    Footnote,
    /// A link in HTML, which is not corrected.
    Html,
    /// It should have been corrected, but this cannot be done without changing more.
    NotCorrected,
    /// A link in the log is none in the record, or the other way round.
    ReadsDifferently,
}

/// Where a link leads once it is corrected.
struct Correction {
    /// How the text has it, with Markdown's own escapes.
    written: String,
    destination: String,
}

/// What to change in a text to move it.
#[derive(Default)]
struct Changes {
    /// Places in order, each with what to write there instead.
    edits: BTreeMap<usize, (usize, String)>,
    /// Definitions to add, one after the other.
    added: Vec<String>,
}

impl<'l> Mover<'l> {
    /// `records` has the IDs as they are, with the files that links to them get.
    pub fn new<'r>(
        log: &'l FilePath,
        text: &'l str,
        records: impl Iterator<Item = (&'r str, &'r FilePath)>,
    ) -> Self {
        Self {
            log,
            text,
            line_end: line_end(text).unwrap_or("\n"),
            links: Links::of(text),
            definitions: Definitions::of(text),
            records: records
                .map(|(id, path)| (id.to_lowercase(), path.clone()))
                .collect(),
            left: Cell::new(MOST_ADDED),
        }
    }

    /// What lines of a record end with, given its text: like the first of them.
    pub fn line_end_for(&self, text: &str) -> &'static str {
        line_end(text).unwrap_or(self.line_end)
    }

    /// Writes the text of an entry for a record at this path.
    pub fn move_to(&self, entry: &Entry, record: &FilePath) -> Moved {
        self.write_for(entry, record, true)
    }

    /// The text that Loadline 0.3.0 wrote for a record, in which a link to a heading of its
    /// own leads to the log (B-011).
    pub fn text_of_0_3_0(&self, entry: &Entry, record: &FilePath) -> String {
        self.write_for(entry, record, false).text
    }

    fn write_for(&self, entry: &Entry, record: &FilePath, keeps_headings: bool) -> Moved {
        let body = Body::new(self.text, entry);
        let links = Links::of_part(&body.text, Some(&self.definitions));
        let headings = if keeps_headings {
            self.headings_in(&body, &links)
        } else {
            HashMap::new()
        };
        let mut notes = self.compare(entry, &body, &links, record);
        let mut corrected = Vec::new();
        let mut changes = Changes::default();
        let mut correct = |own: &str, place: Option<&Range<usize>>, text: &str| {
            let written = place.map_or("", |own| &text[own.clone()]);
            let new = self.correct(own, written, record, &headings);
            let destination = new.as_ref().map_or(own, |new| &new.destination);
            if Place::of_link(record, destination).is_some_and(|own| own.is(self.log)) {
                notes.push((Note::LeadsToLog, start_of(own)));
            }
            let new = new?;
            if place.is_none() {
                notes.push((Note::NotCorrected, start_of(own)));
                return None;
            }
            corrected.push((own.to_owned(), new.destination.clone()));
            Some(new)
        };

        // Where each link has to lead in the end.
        let mut expected = Vec::with_capacity(links.uses.len());
        let mut by_definition = HashMap::new();
        for own in &links.definitions {
            let new = correct(&own.destination, own.place.as_ref(), &body.text);
            by_definition.insert(
                own.range.start,
                new.as_ref().map(|new| new.destination.clone()),
            );
            changes.edit(own.place.as_ref(), new);
        }
        let mut added: HashMap<usize, Option<String>> = HashMap::new();
        let mut labels = Vec::new();
        let mut is_too_long = false;
        for own in &links.uses {
            let new = match &own.source {
                Source::Inline(place) => {
                    let new = correct(&own.destination, place.as_ref(), &body.text);
                    let destination = new.as_ref().map(|new| new.destination.clone());
                    changes.edit(place.as_ref(), new);
                    destination
                }
                Source::Here(_, start) => by_definition.get(start).cloned().flatten(),
                Source::Elsewhere(label) => {
                    let Some(found) = self.definitions.get(label) else {
                        continue;
                    };
                    match added.entry(found.range.start) {
                        Slot::Occupied(own) => own.get().clone(),
                        Slot::Vacant(own) => {
                            labels.push(label.clone());
                            let Some(left) = self.left.get().checked_sub(found.range.len()) else {
                                is_too_long = true;
                                continue;
                            };
                            self.left.set(left);
                            let new = correct(&found.destination, found.place.as_ref(), self.text);
                            let destination = new.as_ref().map(|new| new.destination.clone());
                            let new = self.copy(&found, new.map(|new| new.written));
                            changes.added.push(new);
                            own.insert(destination).clone()
                        }
                    }
                }
            };
            expected.push(new.unwrap_or_else(|| own.destination.clone()));
        }

        let text = if changes.is_empty() && !is_too_long {
            body.text
        } else {
            let line_end = self.line_end_for(&body.text);
            let is_right = |text: &String| !is_too_long && reads_as(text, &links.uses, &expected);
            // The end may be in code or HTML that nothing closes.
            let mut texts = [false, true].into_iter();
            let text = texts.find_map(|is_first| {
                Some(changes.apply(&body.text, line_end, is_first)).filter(is_right)
            });
            text.unwrap_or_else(|| {
                notes.extend(
                    corrected
                        .drain(..)
                        .map(|(old, _)| (Note::NotCorrected, start_of(&old))),
                );
                notes.extend(
                    labels
                        .drain(..)
                        .map(|own| (Note::NotCorrected, format!("[{own}]"))),
                );
                body.text
            })
        };
        notes.extend(
            labels
                .into_iter()
                .map(|own| (Note::Added, format!("[{own}]"))),
        );
        let mut seen = HashSet::new();
        notes.retain(|own| seen.insert(own.clone()));
        Moved {
            text,
            corrected,
            notes,
        }
    }

    /// The headings that an entry takes to its record: their names in the log, and those
    /// that they get in the record, where nothing before the entry counts.
    fn headings_in<'n>(&'n self, body: &Body, links: &'n Links) -> HashMap<&'n str, &'n str> {
        let all = &self.links.headings;
        let own = links.headings.iter().filter_map(|(start, name)| {
            let place = body.place_in_log(*start);
            let position = all.binary_search_by_key(&place, |own| own.0).ok()?;
            Some((all[position].1.as_str(), name.as_str()))
        });
        own.collect()
    }

    /// Finds how to write a link for a record that has these headings, or nothing if it can
    /// stay as it is.
    fn correct(
        &self,
        own: &str,
        written: &str,
        record: &FilePath,
        headings: &HashMap<&str, &str>,
    ) -> Option<Correction> {
        let is_to_log = || match Place::of_link(self.log, own) {
            Some(place) => place.is(self.log),
            None => own.starts_with('#'),
        };
        let name = links::heading_of(own).filter(|_| is_to_log());
        if let Some(name) = name
            && let Some(&new) = headings.get(name.as_str())
        {
            let destination = format!("#{new}");
            let is_right = own.starts_with('#') && name == new;
            return (!is_right).then(|| Correction {
                written: destination.clone(),
                destination,
            });
        }
        let heading = own.split_once('#').map(|(_, heading)| heading);
        if let Some(path) = heading
            .and_then(|own| self.record_in(own))
            .filter(|_| is_to_log())
        {
            let destination = links::relative(record, &path.exact(), "");
            return Some(Correction {
                written: destination.clone(),
                destination,
            });
        }
        let (cut, start) = links::moved(own, written, self.log, record)?;
        Some(Correction {
            written: format!("{start}{}", written.get(cut..).unwrap_or_default()),
            destination: format!("{start}{}", &own[cut..]),
        })
    }

    /// The record that a heading of the log became, given the name that a link has for
    /// it, such as `d-012-title`.
    fn record_in(&self, heading: &str) -> Option<&FilePath> {
        let heading = heading.to_lowercase();
        let (prefix, rest) = heading.split_once('-')?;
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let is_whole = rest[digits..].is_empty() || rest[digits..].starts_with('-');
        let id = &heading[..prefix.len() + 1 + digits];
        self.records.get(id).filter(|_| is_whole)
    }

    /// Writes a definition of the log for a record, with another destination if given.
    fn copy(&self, own: &Definition, destination: Option<String>) -> String {
        let mut text = self.text[own.range.clone()].to_owned();
        if let (Some(place), Some(new)) = (&own.place, destination) {
            let start = own.range.start;
            text.replace_range(place.start - start..place.end - start, &new);
        }
        // In a quote or an item, every line starts with something.
        let is_mark = |letter: char| letter == '>' || letter.is_ascii_whitespace();
        let lines = text.trim_ascii_end().split('\n').enumerate();
        let lines = lines.map(|(index, line)| match index {
            0 => line,
            _ => line.trim_start_matches(is_mark),
        });
        lines.collect::<Vec<_>>().join("\n")
    }

    /// Finds what the text of an entry means only in the log.
    fn compare(
        &self,
        entry: &Entry,
        body: &Body,
        links: &Links,
        record: &FilePath,
    ) -> Vec<(Note, String)> {
        let mut notes = Vec::new();
        let first = self
            .links
            .uses
            .partition_point(|own| own.range.start < entry.range.start);
        let in_log = self.links.uses[first..].iter();
        let in_log = in_log.take_while(|own| own.range.start < entry.range.end);
        let in_log: BTreeMap<_, _> = in_log
            .filter(|own| body.has(own.range.start))
            .map(|own| (own.range.start, own))
            .collect();
        let mut seen = HashSet::new();
        for own in &links.uses {
            let place = body.place_in_log(own.range.start);
            let Some(before) = in_log.get(&place) else {
                notes.push((Note::ReadsDifferently, start_of(&own.destination)));
                continue;
            };
            seen.insert(place);
            if let Source::Here(label, _) = &own.source
                && (&before.destination, &before.title) != (&own.destination, &own.title)
            {
                notes.push((Note::OwnDefinition, format!("[{label}]")));
            }
        }
        let lost = in_log.iter().filter(|(place, _)| !seen.contains(place));
        notes.extend(lost.map(|(_, own)| (Note::ReadsDifferently, start_of(&own.destination))));
        // It is text in the log.
        let gained = links.definitions.iter();
        let gained = gained.filter(|own| self.definitions.get(&own.label).is_none());
        notes.extend(gained.map(|own| (Note::ReadsDifferently, start_of(&own.destination))));

        let first = self
            .links
            .footnotes
            .partition_point(|own| own.1 < entry.range.start);
        let footnotes = self.links.footnotes[first..].iter();
        for (label, _) in footnotes.take_while(|own| own.1 < entry.range.end) {
            let place = self.links.footnote_places.get(label);
            if place.is_some_and(|place| !entry.range.contains(place)) {
                notes.push((Note::Footnote, format!("[^{label}]")));
            }
        }
        for html in &links.html {
            let relative = links_in_html(&body.text[html.clone()]);
            let relative = relative.filter(|own| links::moved(own, "", self.log, record).is_some());
            notes.extend(relative.map(|own| (Note::Html, start_of(own))));
        }
        notes
    }
}

/// The text of an entry as it is in the log, but for the indent of an item.
struct Body<'e> {
    text: String,
    /// Where each part of it starts, with its place in the log.
    parts: Vec<(usize, &'e Range<usize>)>,
}

impl<'e> Body<'e> {
    fn new(log: &str, entry: &'e Entry) -> Self {
        let mut text = String::new();
        let mut parts = Vec::with_capacity(entry.body.len());
        for part in &entry.body {
            text.push_str(&part.before);
            parts.push((text.len(), &part.range));
            text.push_str(&log[part.range.clone()]);
        }
        Self { text, parts }
    }

    fn place_in_log(&self, place: usize) -> usize {
        let before = self.parts.partition_point(|&(start, _)| start <= place);
        match before.checked_sub(1).map(|own| &self.parts[own]) {
            Some((start, range)) => range.start + (place - start),
            None => 0,
        }
    }

    /// Whether it has this place of the log.
    fn has(&self, place: usize) -> bool {
        let before = self
            .parts
            .partition_point(|(_, range)| range.start <= place);
        before > 0 && place < self.parts[before - 1].1.end
    }
}

impl Changes {
    fn edit(&mut self, place: Option<&Range<usize>>, new: Option<Correction>) {
        if let (Some(place), Some(new)) = (place, new) {
            self.edits.insert(place.start, (place.end, new.written));
        }
    }

    fn is_empty(&self) -> bool {
        self.edits.is_empty() && self.added.is_empty()
    }

    /// The new text, with what is added at its end or before everything else.
    fn apply(&self, text: &str, line_end: &str, is_first: bool) -> String {
        let mut new = String::with_capacity(text.len() + 100);
        let added = self.added.join(line_end);
        if is_first && !added.is_empty() {
            new.extend([&added, line_end, line_end]);
        }
        let mut done = 0;
        for (&start, (end, written)) in &self.edits {
            new.push_str(&text[done..start]);
            new.push_str(written);
            done = *end;
        }
        new.push_str(&text[done..]);
        if !is_first && !added.is_empty() {
            if !new.ends_with('\n') {
                new.push_str(line_end);
            }
            new.extend([line_end, &added, line_end]);
        }
        new
    }
}

/// Enough of a link to name it. Thousands of links can share a very long one.
fn start_of(link: &str) -> String {
    link.chars().take(200).collect()
}

/// Whether a text without the rest of the log has the same links as before, which lead
/// where they should.
fn reads_as(text: &str, before: &[Use], destinations: &[String]) -> bool {
    let words = |own: &str| own.split_ascii_whitespace().collect::<Vec<_>>().join(" ");
    let is_same = |(now, (before, destination)): (&Use, (&Use, &String))| {
        now.is_image == before.is_image
            && now.destination == *destination
            && words(&now.title) == words(&before.title)
    };
    let now = Links::of_part(text, None).uses;
    let expected = before.iter().zip(destinations);
    now.len() == before.len() && now.iter().zip(expected).all(is_same)
}

/// What the attributes in a piece of HTML that lead somewhere say, such as `src="a.png"`
/// and `src=a.png`.
fn links_in_html(html: &str) -> impl Iterator<Item = &str> {
    let mut parts = html.split('=').peekable();
    std::iter::from_fn(move || {
        loop {
            let before = parts.next()?.trim_ascii_end().as_bytes();
            let after = parts.peek()?.trim_ascii_start();
            let is_link = ["src", "href", "poster", "srcset"].iter().any(|name| {
                let start = before.len().saturating_sub(name.len());
                before[start..].eq_ignore_ascii_case(name.as_bytes())
            });
            if is_link {
                // It may go on after another `=`, but that is enough to name it.
                let own = match after.chars().next() {
                    Some(quote @ ('"' | '\'')) => after[1..].split(quote).next(),
                    _ => after
                        .split(|own: char| own == '>' || own.is_whitespace())
                        .next(),
                };
                return Some(own.unwrap_or_default());
            }
        }
    })
}

#[cfg(test)]
mod tests;
