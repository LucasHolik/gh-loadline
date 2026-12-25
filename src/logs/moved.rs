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
        let body = Body::new(self.text, entry);
        let links = Links::of_part(&body.text, Some(&self.definitions));
        let mut notes = self.compare(entry, &body, &links, record);
        let mut corrected = Vec::new();
        let mut changes = Changes::default();
        let mut correct = |own: &str, place: Option<&Range<usize>>, text: &str| {
            let new = self.correct(own, place.map_or("", |own| &text[own.clone()]), record);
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

    /// Finds how to write a link for a record, or nothing if it can stay as it is.
    fn correct(&self, own: &str, written: &str, record: &FilePath) -> Option<Correction> {
        let is_to_log = || match Place::of_link(self.log, own) {
            Some(place) => place.is(self.log),
            None => own.starts_with('#'),
        };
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
mod tests {
    use std::path::Path;

    use super::*;
    use crate::config::default_types;
    use crate::logs::split::Split;

    fn path(path: &str) -> FilePath {
        FilePath::from_the_top(Path::new(path))
    }

    const LOG: &str = "docs/log.md";
    const RECORD: &str = "docs/decisions/D-001-a.md";

    /// The first entry of a log as a record, where D-002 is one too.
    fn moved(log: &str) -> Moved {
        let split = Split::new(log, &default_types());
        let (own, other) = (path(RECORD), path("docs/decisions/D-002-b.md"));
        let log_path = path(LOG);
        let records = [("D-001", &own), ("D-002", &other)];
        let mover = Mover::new(&log_path, log, records.into_iter());
        mover.move_to(&split.entries[0], &own)
    }

    /// The new text of an entry with this text, in which nothing needs a note.
    #[track_caller]
    fn text(entry: &str) -> String {
        let moved = moved(&format!("### D-001. A\n\n{entry}"));
        assert_eq!(moved.notes, [], "{entry:?}");
        moved.text
    }

    #[test]
    fn a_link_keeps_all_but_the_way_to_its_file() {
        for (old, new) in [
            ("[a](b.md)", "[a](../b.md)"),
            ("![a](b.png \"T *x*\")", "![a](../b.png \"T *x*\")"),
            ("[a](  <b c.md>  'T'  )", "[a](  <../b c.md>  'T'  )"),
            ("[a](b%20c.md#d%20e)", "[a](../b%20c.md#d%20e)"),
            ("[a](b.md?x=1&amp;y=2#z)", "[a](../b.md?x=1&amp;y=2#z)"),
            ("[a](b\\_c\\(.md)", "[a](../b\\_c\\(.md)"),
            ("[a](b(c).md)", "[a](../b(c).md)"),
            ("[a](\n  b.md)", "[a](\n  ../b.md)"),
            ("> [a](\n> b.md)", "> [a](\n> ../b.md)"),
            (
                "| a |\n| - |\n| [a\\|b](c.md) |",
                "| a |\n| - |\n| [a\\|b](../c.md) |",
            ),
            ("[a\\](b](c.md)", "[a\\](b](../c.md)"),
            ("[`](b.md)`](c.md)", "[`](b.md)`](../c.md)"),
            ("[![a](b.png)](c.md)", "[![a](../b.png)](../c.md)"),
            ("[](b.md)", "[](../b.md)"),
            ("[a](./b.md)", "[a](../b.md)"),
            ("[a](../src/a.rs)", "[a](../../src/a.rs)"),
            ("[a](decisions/D-009-x.md)", "[a](D-009-x.md)"),
            ("[a](../docs/decisions/D-009-x.md)", "[a](D-009-x.md)"),
            // Not a web address, which it would be without the folder.
            ("[a](decisions/x:y.md)", "[a](../decisions/x:y.md)"),
            ("[a](decisions/)", "[a](../decisions/)"),
            ("[a](decisions)", "[a](../decisions)"),
            ("[a](.)", "[a](..)"),
            ("[a](..)", "[a](../..)"),
            ("[a](../#x)", "[a](../../#x)"),
            // Out of the repository, as to the issues on GitHub. From above the top, no
            // name leads back.
            ("[a](../../docs/x.md)", "[a](../../../docs/x.md)"),
            ("[a](../../issues/1)", "[a](../../../issues/1)"),
            (
                "[a][b]\n\n[b]: <c d.md>\n  'T'",
                "[a][b]\n\n[b]: <../c d.md>\n  'T'",
            ),
            ("> [a\\]]: b.md\n\n[a\\]]", "> [a\\]]: ../b.md\n\n[a\\]]"),
            ("[a](#d-002-b)", "[a](D-002-b.md)"),
            ("[a](#D-002)", "[a](D-002-b.md)"),
            ("[a](log.md#d-002-b \"T\")", "[a](D-002-b.md \"T\")"),
            ("[a](#d-001-a)", "[a](D-001-a.md)"),
        ] {
            assert_eq!(text(old), new, "{old:?}");
            let crlf = old.replace('\n', "\r\n");
            assert_eq!(text(&crlf), new.replace('\n', "\r\n"), "{crlf:?}");
        }
    }

    #[test]
    fn what_leads_nowhere_in_particular_stays() {
        for own in [
            "[a](https://example.com/b.md)",
            "[a](mailto:me@example.com)",
            "[a](/b.md)",
            "[a](//example.com/b.md)",
            "[a](C:/b.md)",
            "[a]()",
            "[a](<>)",
            "<https://example.com/b.md>",
            "`[a](b.md)`",
            "```\n[a](b.md)\n[c]: d.md\n```",
            "    [a](b.md)",
            "\\[a](b.md)",
            "[a] [b][c]",
            "docs/b.md",
        ] {
            assert_eq!(text(own), own);
        }
    }

    #[test]
    fn a_link_to_the_log_is_named() {
        for (old, new) in [
            ("#context", "../log.md#context"),
            ("#d-003-c", "../log.md#d-003-c"),
            ("#d-0021", "../log.md#d-0021"),
            ("#d-002x", "../log.md#d-002x"),
            ("log.md", "../log.md"),
            ("log.md#x", "../log.md#x"),
            ("?plain=1#L5", "../log.md?plain=1#L5"),
        ] {
            let moved = moved(&format!("### D-001. A\n\n[a]({old})\n"));
            assert_eq!(moved.text, format!("[a]({new})\n"));
            assert_eq!(moved.notes, [(Note::LeadsToLog, old.to_owned())]);
        }
    }

    /// Otherwise the link would become plain text.
    #[test]
    fn a_definition_from_elsewhere_is_added() {
        let log = "> [Ref One]: b.md\n>   \"T\"\n\n### D-001. A\n\n[a][ref  one], [ref ONE][], [ref one] and \
                   [x].\n\n### D-002. B\n\n[x]: https://example.com\n[y]: z.md\n";
        let moved = moved(log);
        let expected = "[a][ref  one], [ref ONE][], [ref one] and [x].\n\n[Ref One]: ../b.md\n\"T\"\n\
                        [x]: https://example.com\n";
        assert_eq!(moved.text, expected);
        let added = ["[ref one]", "[x]"].map(|own| (Note::Added, own.to_owned()));
        assert_eq!(moved.notes, added);
    }

    /// Code that nothing closes goes on to the end, and would take the definition with it.
    #[test]
    fn a_definition_that_cannot_be_at_the_end_is_at_the_start() {
        let log = "[x]: b.md\n\n### D-001. A\n\n[x]\n\n```\ncode\n";
        let new = moved(log);
        assert_eq!(new.text, "[x]: ../b.md\n\n[x]\n\n```\ncode\n");
        assert_eq!(new.notes, [(Note::Added, "[x]".to_owned())]);
    }

    #[test]
    fn definitions_in_the_entry_stay_where_they_are() {
        let new = moved("### D-001. A\n\n[x]\n\n[x]: b.md\n[y]: c.md\n[y]: d.md\n");
        assert_eq!(new.text, "[x]\n\n[x]: ../b.md\n[y]: ../c.md\n[y]: d.md\n");
        assert_eq!(new.notes, []);
    }

    #[test]
    fn what_means_something_else_without_the_log_is_named() {
        for (log, text, notes) in [
            (
                "[x]: b.md\n\n### D-001. A\n\n[x]\n\n[x]: c.md\n",
                "[x]\n\n[x]: ../c.md\n",
                vec![(Note::OwnDefinition, "[x]")],
            ),
            (
                "### D-001. A\n\nA[^1] and [^2].\n\n[^2]: Two.\n\n### D-002. B\n\n[^1]: One.\n",
                "A[^1] and [^2].\n\n[^2]: Two.\n",
                vec![(Note::Footnote, "[^1]")],
            ),
            (
                "### D-001. A\n\n<img src=\"b.png\"> <a HREF = 'c.md'> <a href=\"https://a.b\">\n",
                "<img src=\"b.png\"> <a HREF = 'c.md'> <a href=\"https://a.b\">\n",
                vec![(Note::Html, "b.png"), (Note::Html, "c.md")],
            ),
            (
                "### D-001. A\n\n<img src=b.png> <a class=x HREF = c.md>\n\n<video poster=\"d.png\" \
                 src=/e></video> <source srcset='f.png 2x'> <img src=https://a.b/g.png src=>\n",
                "<img src=b.png> <a class=x HREF = c.md>\n\n<video poster=\"d.png\" src=/e></video> \
                 <source srcset='f.png 2x'> <img src=https://a.b/g.png src=>\n",
                ["b.png", "c.md", "d.png", "f.png 2x"]
                    .map(|own| (Note::Html, own))
                    .to_vec(),
            ),
        ] {
            let new = moved(log);
            assert_eq!(new.text, text);
            let notes: Vec<_> = notes
                .iter()
                .map(|&(own, text)| (own, text.to_owned()))
                .collect();
            assert_eq!(new.notes, notes, "{log:?}");
        }
    }

    /// The text of an item loses its indent, and so do the lines of a link in it.
    #[test]
    fn links_in_an_item_are_corrected_too() {
        let log = "[x]: b.md\r\n\r\n- **D-001. A.** See [a](\r\n  c.md) and [x].\r\n\r\n  \
                   [y](#d-002)\n- **D-002. B.**\n";
        let expected = "See [a](\r\n../c.md) and [x].\r\n\r\n[y](D-002-b.md)\n\r\n[x]: ../b.md\r\n";
        assert_eq!(moved(log).text, expected);
    }

    /// One long definition that thousands of entries use must not fill the disk.
    #[test]
    fn only_so_much_is_added() {
        let log = "[x]: b.md\n\n### D-001. A\n\n[x] [y](c.md)\n";
        let split = Split::new(log, &default_types());
        let (log_path, record) = (path(LOG), path(RECORD));
        let mover = Mover::new(&log_path, log, std::iter::empty());
        mover.left.set("[x]: b.md".len());
        let expected = "[x] [y](../c.md)\n\n[x]: ../b.md\n";
        assert_eq!(mover.move_to(&split.entries[0], &record).text, expected);
        let new = mover.move_to(&split.entries[0], &record);
        assert_eq!(new.text, "[x] [y](c.md)\n");
        assert_eq!(new.corrected, []);
        let expected = ["[x]", "c.md"].map(|own| (Note::NotCorrected, own.to_owned()));
        assert_eq!(new.notes.len(), 2, "{:?}", new.notes);
        assert!(
            expected.iter().all(|own| new.notes.contains(own)),
            "{:?}",
            new.notes
        );
    }

    /// Puts pieces of Markdown together at random. Whatever comes out, each link leads to
    /// the same place as before, and nothing but links has changed.
    #[test]
    fn any_link_leads_to_the_same_place() {
        const PIECES: [&str; 40] = [
            "[a](b.md)",
            "![i](../c%20d.png \"t\")",
            "[r]",
            "[r][s]",
            "[S][]",
            "[a](<x y.md>)",
            "[r]: e.md\n",
            "[s]: <f g.md> 't'\n",
            "[t]: ./../h.md#i\n",
            "`",
            "```",
            "```\n",
            "\n",
            "\n\n",
            "> ",
            "- ",
            "  ",
            "    ",
            "\\",
            "*",
            "[",
            "]",
            "(",
            ")",
            "<",
            ">",
            "](",
            "]: ",
            "<!--",
            "-->",
            "| a | b |\n| - | - |\n",
            "&amp;",
            "a",
            "[a](#d-002)",
            "[a](decisions/j.md)",
            "<b href=\"k.md\">",
            "<https://a.b>",
            "[^1]",
            "[^1]: ",
            "\r\n",
        ];
        let mut state = 7_u64;
        let mut next = |below: usize| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            usize::try_from(state >> 33).unwrap() % below
        };
        let (log_path, record) = (path(LOG), path(RECORD));
        let other = path("docs/decisions/D-002-b.md");
        let mut corrected = 0;
        for _ in 0..5_000 {
            let mut some = |most| -> String {
                (0..next(most))
                    .map(|_| PIECES[next(PIECES.len())])
                    .collect()
            };
            let log = format!(
                "{}\n\n## x\n### D-001. A\n\n{}\n## y\n{}",
                some(6),
                some(14),
                some(6)
            );
            let split = Split::new(&log, &default_types());
            let Some(entry) = split.entries.first() else {
                continue;
            };
            let mover = Mover::new(&log_path, &log, [("D-002", &other)].into_iter());
            let before = Body::new(&log, entry).text;
            let new = mover.move_to(entry, &record);
            corrected += new.corrected.len();
            let old = Links::of_part(&before, Some(&mover.definitions)).uses;
            let now = Links::of_part(&new.text, None).uses;
            if new
                .notes
                .iter()
                .any(|(note, _)| *note == Note::NotCorrected)
            {
                continue;
            }
            assert_eq!(old.len(), now.len(), "{log:?} became {:?}", new.text);
            for (old, now) in old.iter().zip(&now) {
                let expected = match Place::of_link(&log_path, &old.destination) {
                    None if old.destination == "#d-002" => Place::of_link(&other, "D-002-b.md"),
                    place => place,
                };
                let place = Place::of_link(&record, &now.destination);
                assert_eq!(place, expected, "{log:?} became {:?}", new.text);
            }
        }
        // Otherwise this shows nothing.
        assert!(corrected > 2_000, "{corrected}");
    }
}
