//! Splits the text of a log into its entries and the lines that belong to none.
//! Every line is in exactly one of these.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};
use std::ops::Range;

use super::label::{Label, Labels, Start, Title, TitleKind};
use crate::config::RecordType;
use crate::frontmatter;
use crate::markdown::{Block, BlockKind, Outline};
use crate::records;
use crate::text::Lines;

/// The first word of what people write before the day on which something was decided
/// or found. When it was fixed or is due is another matter.
const BEFORE_A_DATE: [&str; 10] = [
    "date", "dated", "decided", "accepted", "created", "recorded", "reported", "opened", "found",
    "added",
];
/// The most bytes of a line that may be a date, and of a heading that may be a status.
const LONGEST_LINE: usize = 300;

/// A log in pieces, each list in the order of their places.
#[derive(Default)]
pub struct Split {
    pub entries: Vec<Entry>,
    pub rest: Vec<Rest>,
    /// IDs that no entry has, although a line starts with them as an entry does. Each
    /// is here once.
    pub strays: Vec<Stray>,
    /// Prefixes that no type has, but that headings and items start with as if they
    /// were those of IDs.
    pub unknown: BTreeMap<String, Unknown>,
}

/// What would become one record.
pub struct Entry {
    pub id: String,
    /// The position of its type in those of the config.
    pub record_type: usize,
    pub title: Title,
    /// From the headings above it, or nothing if they do not say.
    pub status: Option<String>,
    /// As `YYYY-MM-DD`.
    pub date: Option<String>,
    /// The text of the record, which may be empty.
    pub body: Vec<Part>,
    /// Its lines in the log, all of them whole.
    pub range: Range<usize>,
    /// The first and the last of them, counting from 1.
    pub lines: (usize, usize),
}

/// A part of the text of a record: a place in the log, and white space to put before
/// it.
#[derive(Debug, PartialEq)]
pub struct Part {
    pub before: Cow<'static, str>,
    pub range: Range<usize>,
}

/// Whole lines that belong to no entry.
pub struct Rest {
    pub kind: RestKind,
    pub range: Range<usize>,
    /// The first and the last line, counting from 1.
    pub lines: (usize, usize),
}

#[derive(Debug, PartialEq)]
pub enum RestKind {
    Blank,
    Frontmatter,
    /// The title of the log or of a section.
    Heading,
    /// A line across the page.
    Rule,
    Text,
    /// Almost like an entry. This says why it is none, and is safe to print.
    Refused(String),
}

pub struct Stray {
    pub id: String,
    pub line: usize,
    /// The position of the entry that has the line, if any.
    pub entry: Option<usize>,
}

/// How often a prefix comes, with the first ID that has it.
pub struct Unknown {
    pub number: usize,
    pub id: String,
    pub line: usize,
}

/// A heading above entries, which may say what their status is.
struct Section {
    level: u8,
    /// In lower case, without the marks around it. Empty if it is too long to be one.
    name: String,
}

/// A heading with everything below it, until something ends it.
struct Open<'t> {
    level: u8,
    /// Where its first line starts, and where the text below it does.
    start: usize,
    body: usize,
    content: Content<'t>,
    /// The lines of the rules in it.
    rules: Vec<Range<usize>>,
}

enum Content<'t> {
    Entry {
        label: Start<'t>,
        /// The position of its heading.
        block: usize,
        status: Option<String>,
    },
    Refused(String),
}

struct Splitter<'t> {
    text: &'t str,
    types: &'t [RecordType],
    outline: Outline,
    /// What a line of the log ends with.
    line_end: &'static str,
    sections: Vec<Section>,
    split: Split,
    /// Where the last piece ends.
    cursor: usize,
    /// Each goes through the text once: for the pieces, and for `unknown`.
    lines: Lines<'t>,
    unknown_lines: Lines<'t>,
}

impl Split {
    pub fn new(text: &str, types: &[RecordType]) -> Self {
        let labels = Labels::new(types);
        let mut outline = Outline::parse(text);
        let blocks = std::mem::take(&mut outline.blocks);
        let mut splitter = Splitter {
            text,
            types,
            outline,
            line_end: if text.contains("\r\n") { "\r\n" } else { "\n" },
            sections: Vec::new(),
            split: Self::default(),
            cursor: 0,
            lines: Lines::new(text),
            unknown_lines: Lines::new(text),
        };
        let body = frontmatter::split(text).and_then(|document| document.body_start());
        if let Some(end) = body {
            splitter.add_rest(0..end, RestKind::Frontmatter);
        }
        splitter.read(&labels, &blocks);
        splitter.fill(text.len());
        let mut split = splitter.split;
        split.strays = find_strays(text, &labels, &split);
        split
    }
}

impl<'t> Splitter<'t> {
    fn read(&mut self, labels: &Labels<'t>, blocks: &[Block]) {
        let read = |own: &Block| match own.kind {
            BlockKind::Rule => Label::Other,
            _ => labels.read(self.text, own),
        };
        let mut found: Vec<_> = blocks.iter().map(read).collect();
        let with_heading = with_heading(blocks, &found);
        let mut open: Option<Open> = None;
        for (position, block) in blocks.iter().enumerate() {
            let label = std::mem::replace(&mut found[position], Label::Other);
            let BlockKind::Heading(level) = block.kind else {
                match &mut open {
                    None => self.read_item_or_rule(block, label, &with_heading),
                    // In an entry with a heading, an item is a part of its text.
                    Some(open) if block.kind == BlockKind::Rule => {
                        open.rules.push(self.whole_lines(&block.range));
                    }
                    Some(_) => {}
                }
                continue;
            };
            let is_below = open.as_ref().is_some_and(|own| level > own.level);
            let is_open = |id: &str| match open.as_ref().map(|own| &own.content) {
                Some(Content::Entry { label, .. }) => label.id == id,
                _ => false,
            };
            let mut kind = RestKind::Heading;
            let content = match label {
                // Below another entry, one with a heading of its own elsewhere is only
                // mentioned, and so is that entry itself.
                Label::Entry(label)
                    if !is_below || !with_heading.contains(label.id) && !is_open(label.id) =>
                {
                    Some(Content::Entry {
                        status: self.status(level, label.record_type),
                        block: position,
                        label,
                    })
                }
                _ if is_below => continue,
                Label::Refused(reason) => Some(Content::Refused(reason)),
                // What is below it may be entries.
                Label::Several(reason) => {
                    kind = RestKind::Refused(reason);
                    None
                }
                Label::Unknown(id) => {
                    self.add_unknown(id, block);
                    None
                }
                _ => None,
            };
            let own = self.whole_lines(&block.range);
            self.close(open.take(), blocks, own.start);
            if let Some(content) = content {
                open = Some(Open {
                    level,
                    start: own.start,
                    body: own.end,
                    content,
                    rules: Vec::new(),
                });
            } else {
                self.sections.retain(|above| above.level < level);
                let name = &self.text[block.text.clone()];
                self.sections.push(Section::new(level, name));
                self.add_rest(own, kind);
            }
        }
        self.close(open, blocks, self.text.len());
    }

    /// Reads what is not below the heading of an entry.
    fn read_item_or_rule(&mut self, block: &Block, label: Label<'t>, with_heading: &HashSet<&str>) {
        // Anything in an item that is an entry is a part of it.
        if block.range.start < self.cursor {
            return;
        }
        match label {
            Label::Other if block.kind == BlockKind::Rule => {
                self.add_rest(self.whole_lines(&block.range), RestKind::Rule);
            }
            // It only mentions one, as a table of contents does.
            Label::Entry(label) if with_heading.contains(label.id) => {}
            Label::Entry(label) => {
                let range = self.whole_lines(&block.range);
                let (title, after) = label.title(self.text, block);
                let is_whole = title.kind != TitleKind::Changed;
                let after = if is_whole { after } else { block.text.start };
                let status = self.status(u8::MAX, label.record_type);
                let body = self.without_indent(block, after, range.end);
                self.add_entry(&label, title, status, body, range, after);
            }
            Label::Refused(reason) | Label::Several(reason) => {
                self.add_rest(self.whole_lines(&block.range), RestKind::Refused(reason));
            }
            Label::Unknown(id) => self.add_unknown(id, block),
            Label::Other => {}
        }
    }

    /// Ends what is below a heading at this place, but for blank lines and rules, which
    /// only separate it from what comes next.
    fn close(&mut self, open: Option<Open<'t>>, blocks: &[Block], end: usize) {
        let Some(mut open) = open else {
            return;
        };
        let mut end = self.without_blank_lines(open.body, end);
        let mut after = Vec::new();
        while let Some(rule) = open.rules.pop_if(|own| own.end == end) {
            end = self.without_blank_lines(open.body, rule.start);
            after.push(rule);
        }
        self.add_open(open, blocks, end);
        for rule in after.into_iter().rev() {
            self.add_rest(rule, RestKind::Rule);
        }
    }

    /// Adds a heading with everything below it up to this place.
    fn add_open(&mut self, open: Open<'t>, blocks: &[Block], end: usize) {
        let range = open.start..end;
        let (label, block, status) = match open.content {
            Content::Refused(reason) => return self.add_rest(range, RestKind::Refused(reason)),
            Content::Entry {
                label,
                block,
                status,
            } => (label, &blocks[block], status),
        };
        let (title, _) = label.title(self.text, block);
        let mut body = Vec::new();
        if title.kind == TitleKind::Changed {
            body.push(Part {
                before: "".into(),
                range: block.text.clone(),
            });
        }
        let mut start = open.body;
        while let Some(line) = self.text[start..end].split_inclusive('\n').next()
            && line.trim_ascii().is_empty()
        {
            start += line.len();
        }
        if start < end {
            let before = if body.is_empty() {
                "".into()
            } else {
                self.line_end.repeat(2).into()
            };
            body.push(Part {
                before,
                range: start..end,
            });
        }
        self.add_entry(&label, title, status, body, range, open.body);
    }

    fn add_entry(
        &mut self,
        label: &Start,
        title: Title,
        status: Option<String>,
        body: Vec<Part>,
        range: Range<usize>,
        after_title: usize,
    ) {
        self.fill(range.start);
        self.cursor = range.end;
        let entry = Entry {
            id: label.id.to_owned(),
            record_type: label.record_type,
            title,
            status,
            date: self.date(after_title..range.end),
            body,
            lines: self.numbers(&range),
            range,
        };
        self.split.entries.push(entry);
    }

    fn add_rest(&mut self, range: Range<usize>, kind: RestKind) {
        self.fill(range.start);
        self.cursor = range.end;
        let lines = self.numbers(&range);
        self.split.rest.push(Rest { kind, range, lines });
    }

    /// Adds the lines up to a place that nothing else has: blank ones, text, and blank
    /// ones again, where there are any.
    fn fill(&mut self, end: usize) {
        let start = self.cursor;
        let text_end = self.without_blank_lines(start, end);
        let mut text_start = start;
        for line in self.text[start..text_end].split_inclusive('\n') {
            if !line.trim_ascii().is_empty() {
                break;
            }
            text_start += line.len();
        }
        for (range, kind) in [
            (start..text_start, RestKind::Blank),
            (text_start..text_end, RestKind::Text),
            (text_end..end, RestKind::Blank),
        ] {
            if !range.is_empty() {
                let lines = self.numbers(&range);
                self.split.rest.push(Rest { kind, range, lines });
            }
        }
        self.cursor = end;
    }

    fn add_unknown(&mut self, id: &str, block: &Block) {
        let prefix = id.split('-').next().unwrap_or_default();
        if let Some(known) = self.split.unknown.get_mut(prefix) {
            known.number += 1;
            return;
        }
        let first = Unknown {
            number: 1,
            id: id.to_owned(),
            line: self.unknown_lines.at(block.text.start),
        };
        self.split.unknown.insert(prefix.to_owned(), first);
    }

    /// The status that the headings above an entry of this level give it.
    fn status(&mut self, level: u8, record_type: usize) -> Option<String> {
        // Many logs have their entries at the level of the sections.
        self.sections.retain(|own| own.level <= level);
        let own_type = &self.types[record_type];
        for (steps, section) in self.sections.iter().rev().enumerate() {
            let is_named = |own: &str| own.to_lowercase() == section.name;
            let mut own = own_type.statuses.iter().map(|(_, own)| own);
            if let Some(status) = own.find(|own| is_named(own)) {
                return Some(status.clone());
            }
            let closed = match own_type.name.as_str() {
                "decision" => "accepted",
                "bug" => "fixed",
                _ => "",
            };
            let is_closed = section.name == "closed";
            // A heading in between may say how it was closed.
            if is_closed && steps == 0 && own_type.group_of(closed).is_some() {
                return Some(closed.to_owned());
            }
            // One that means something else must not be passed over.
            let mut all = self.types.iter().flat_map(|own| &own.statuses);
            if is_closed || all.any(|(_, own)| is_named(own)) {
                return None;
            }
        }
        None
    }

    /// The date of an entry, if exactly one of its lines clearly has it.
    fn date(&self, range: Range<usize>) -> Option<String> {
        let mut start = range.start;
        let mut dates = self.text[range].split_inclusive('\n').filter_map(|line| {
            let own = start;
            start += line.len();
            date_in(line).filter(|_| !self.outline.is_in_fences(own))
        });
        let first = dates.next()?;
        dates.next().is_none().then_some(first)
    }

    /// The text of an item from a place on, without the spaces that only make it a part
    /// of the item. What they would do to the rest, tabs included, stays the same.
    fn without_indent(&self, block: &Block, start: usize, end: usize) -> Vec<Part> {
        let line_start = self.line_start(block.text.start);
        let marker = &self.text[line_start..block.text.start];
        // A paragraph that starts below its marker does not show how wide that is.
        let is_below = block.range.start < line_start;
        let indent = if is_below {
            let marker_start = self.line_start(block.range.start);
            let line = &self.text[marker_start..line_start];
            columns(line.trim_ascii_end()) + 1
        } else {
            columns(marker)
        };

        let mut parts: Vec<Part> = Vec::new();
        let mut line_start = start;
        for line in self.text[start..end].split_inclusive('\n') {
            let (own_start, own_end) = (line_start, line_start + line.len());
            line_start = own_end;
            let is_blank = line.trim_ascii().is_empty();
            if is_blank && parts.is_empty() {
                continue;
            }
            let spaces = line.len() - line.trim_start_matches([' ', '\t']).len();
            let (skipped, before) = if own_start == start {
                (0, 0)
            } else if parts.is_empty() && own_start < block.text.end {
                // The rest of a paragraph, of which the start is in the title.
                (spaces, 0)
            } else {
                let is_code = is_blank || self.outline.is_in_fences(own_start);
                skip_columns(&line[..spaces], indent, is_code)
            };
            let range = own_start + skipped..own_end;
            match parts.last_mut() {
                Some(last) if before == 0 && last.range.end == range.start => {
                    last.range.end = range.end;
                }
                _ => parts.push(Part {
                    before: " ".repeat(before).into(),
                    range,
                }),
            }
        }
        parts
    }

    /// The first and the last line of a range, which must not come before the last one.
    fn numbers(&mut self, range: &Range<usize>) -> (usize, usize) {
        let first = self.lines.at(range.start);
        let own = &self.text.as_bytes()[range.clone()];
        let own = own.strip_suffix(b"\n").unwrap_or(own);
        let more = own.iter().filter(|&&byte| byte == b'\n').count();
        (first, first + more)
    }

    /// Where the lines of a block start and end, without blank ones at its end. They
    /// never start in the last piece.
    fn whole_lines(&self, range: &Range<usize>) -> Range<usize> {
        // The parser may count the end of the line above.
        let own = &self.text[range.clone()];
        let blank = own.len() - own.trim_ascii_start().len();
        let start = self.line_start(range.start + blank).max(self.cursor);
        start..self.without_blank_lines(start, self.line_end_after(range.end))
    }

    fn line_start(&self, place: usize) -> usize {
        let before = self.text[..place].rfind(['\n', '\r']);
        before.map_or(0, |end| end + 1)
    }

    /// Where the line that ends at or after this place ends, with its line ending.
    fn line_end_after(&self, place: usize) -> usize {
        if self.text[..place].ends_with(['\n', '\r']) && !self.text[place..].starts_with('\n') {
            return place;
        }
        let Some(end) = self.text[place..].find(['\n', '\r']) else {
            return self.text.len();
        };
        let end = place + end;
        let is_pair = self.text[end..].starts_with("\r\n");
        end + 1 + usize::from(is_pair)
    }

    /// The end of the last line that is not blank, between two ends of lines.
    fn without_blank_lines(&self, start: usize, end: usize) -> usize {
        let text = self.text[start..end].trim_ascii_end();
        if text.is_empty() {
            start
        } else {
            self.line_end_after(start + text.len())
        }
    }
}

impl Section {
    fn new(level: u8, name: &str) -> Self {
        let name = if name.len() > LONGEST_LINE {
            String::new()
        } else {
            let name = name.trim_matches(|own: char| !own.is_alphanumeric());
            name.to_lowercase()
        };
        Self { level, name }
    }
}

/// The IDs of entries with a heading that is not below that of another entry.
fn with_heading<'t>(blocks: &[Block], labels: &[Label<'t>]) -> HashSet<&'t str> {
    let mut found = HashSet::new();
    let mut open = u8::MAX;
    for (block, label) in blocks.iter().zip(labels) {
        let BlockKind::Heading(level) = block.kind else {
            continue;
        };
        if level > open {
            continue;
        }
        open = match label {
            Label::Entry(label) => {
                found.insert(label.id);
                level
            }
            Label::Refused(_) => level,
            _ => u8::MAX,
        };
    }
    found
}

/// Finds lines that start with an ID that no entry has. They may be in a table or a
/// quote, inside another entry, or in code that never ends.
fn find_strays(text: &str, labels: &Labels, split: &Split) -> Vec<Stray> {
    let mut known: HashSet<&str> = split.entries.iter().map(|own| own.id.as_str()).collect();
    let is_refused = |own: &&Rest| matches!(own.kind, RestKind::Refused(_));
    let refused = split.rest.iter().filter(is_refused);
    let refused: HashSet<_> = refused.map(|own| own.lines.0).collect();
    let mut strays = Vec::new();
    let mut place = 0;
    for (index, line) in text.split_inclusive('\n').enumerate() {
        let start = place;
        place += line.len();
        let marked = line.trim_start();
        let own = marked.trim_start_matches(|letter: char| !letter.is_alphanumeric());
        // Such as `12. D-012`.
        let after_digits = own.trim_start_matches(|letter: char| letter.is_ascii_digit());
        let in_list = after_digits
            .strip_prefix(". ")
            .or(after_digits.strip_prefix(") "));
        let in_list = in_list.filter(|_| after_digits.len() < own.len());
        let own = in_list.map_or(own, |rest| {
            rest.trim_start_matches(|letter: char| !letter.is_alphanumeric())
        });
        let Some((id, _)) = labels.id_at_start(own) else {
            continue;
        };
        let after = split
            .entries
            .partition_point(|own| own.range.start <= start);
        let entry = after.checked_sub(1);
        let entry = entry.filter(|&own| start < split.entries[own].range.end);
        // In an entry, a line may start with one only because the text goes on there.
        let is_text = entry.is_some() && own.len() == marked.len();
        if !is_text && !refused.contains(&(index + 1)) && known.insert(id) {
            strays.push(Stray {
                id: id.to_owned(),
                line: index + 1,
                entry,
            });
        }
    }
    strays
}

/// The date in a line that says when something was decided or found, and little else:
/// `2026-12-24`, `**Date**: 2026-12-24` or `Decided by: somebody, 2026-12-24.`
fn date_in(line: &str) -> Option<String> {
    if line.len() > LONGEST_LINE {
        return None;
    }
    let line = line.replace(['*', '_', '`'], "");
    let line = line.trim();
    let line = line.strip_prefix(['-', '+']).unwrap_or(line).trim_start();
    let line = line.strip_suffix('.').unwrap_or(line);
    let value = match line.split_once(':') {
        Some((label, value)) => {
            let first = label.split_whitespace().next()?.to_lowercase();
            BEFORE_A_DATE.contains(&&*first).then_some(value)?
        }
        None if records::is_date(line) => line,
        None => return None,
    };
    let value = value.trim();
    let value = value.strip_suffix(')').unwrap_or(value);
    let is_end = |letter: char| letter.is_whitespace() || letter == '(' || letter == ',';
    let is_date = |own: &&str| records::is_date(own);
    let last = value.rsplit(is_end).next().filter(is_date)?;
    let has_another = value[..value.len() - last.len()].split(is_end).any(|own| {
        let own = own.trim_matches(|letter: char| !letter.is_alphanumeric());
        records::is_date(own)
    });
    (!has_another).then(|| last.to_owned())
}

/// How many columns a text takes from the start of a line. A tab goes on to the next
/// multiple of four.
fn columns(text: &str) -> usize {
    text.chars().fold(0, |column, letter| match letter {
        '\t' => column / 4 * 4 + 4,
        _ => column + 1,
    })
}

/// How many bytes of the spaces before a line to leave out for so many columns, and how
/// many spaces to write instead of what is cut. Tabs in code stay whole, but for one
/// that is cut. Elsewhere they become spaces if they would mean something else further
/// to the left.
fn skip_columns(spaces: &str, indent: usize, is_code: bool) -> (usize, usize) {
    let mut column = 0;
    let mut skipped = 0;
    for letter in spaces.chars() {
        if column >= indent {
            break;
        }
        column = match letter {
            '\t' => column / 4 * 4 + 4,
            _ => column + 1,
        };
        skipped += 1;
    }
    let left = column.saturating_sub(indent);
    let has_tabs = spaces[skipped..].contains('\t');
    if is_code || !has_tabs || indent.is_multiple_of(4) && left == 0 {
        (skipped, left)
    } else {
        (spaces.len(), columns(spaces) - indent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::default_types;
    use crate::new::LONGEST_TITLE;

    fn split(text: &str) -> Split {
        Split::new(text, &default_types())
    }

    fn body(text: &str, entry: &Entry) -> String {
        let parts = entry.body.iter();
        parts
            .map(|part| format!("{}{}", part.before, &text[part.range.clone()]))
            .collect()
    }

    /// The titles and texts of all entries.
    fn records(text: &str) -> Vec<(String, String)> {
        let split = split(text);
        let entries = split.entries.iter();
        entries
            .map(|own| (own.title.text.clone(), body(text, own)))
            .collect()
    }

    /// The title and text of the only entry.
    #[track_caller]
    fn record(text: &str) -> (String, String) {
        let mut found = records(text);
        assert_eq!(found.len(), 1, "{text:?}: {found:?}");
        found.remove(0)
    }

    /// The letters and digits of a text, which no mark of Markdown has.
    fn letters(text: &str) -> String {
        text.chars().filter(|own| own.is_alphanumeric()).collect()
    }

    /// Checks everything that must be true of any log.
    #[track_caller]
    fn assert_whole(text: &str) {
        let split = split(text);
        let entries = split.entries.iter().map(|own| (&own.range, own.lines));
        let rest = split.rest.iter().map(|own| (&own.range, own.lines));
        let mut pieces: Vec<_> = entries.chain(rest).collect();
        pieces.sort_by_key(|(range, _)| range.start);
        let joined: String = pieces
            .iter()
            .map(|(own, _)| &text[(*own).clone()])
            .collect();
        assert_eq!(joined, text);
        let mut end = 0;
        for (range, lines) in &pieces {
            assert_eq!(range.start, end, "{text:?}");
            assert!(range.end > range.start, "{text:?}");
            end = range.end;
            let before = &text[..range.start];
            assert!(
                before.is_empty() || before.ends_with(['\n', '\r']),
                "{text:?}"
            );
            let before = |place: usize| text.as_bytes()[..place].iter();
            let line = |place| before(place).filter(|&&byte| byte == b'\n').count() + 1;
            assert_eq!(*lines, (line(range.start), line(range.end - 1)), "{text:?}");
        }

        for entry in &split.entries {
            let mut place = entry.range.start;
            for part in &entry.body {
                assert!(part.range.start >= place, "{text:?}");
                assert!(part.before.trim().is_empty());
                place = part.range.end;
            }
            assert!(place <= entry.range.end, "{text:?}");
            // What the body does not have is in the title.
            let whole = letters(&text[entry.range.clone()]);
            let body = letters(&body(text, entry));
            let head = whole.strip_suffix(&body);
            let head = head.unwrap_or_else(|| panic!("{text:?}: {body:?} is not at the end"));
            match entry.title.kind {
                TitleKind::Changed => {}
                kind => {
                    let title = match kind {
                        TitleKind::Missing => "",
                        _ => &entry.title.text,
                    };
                    let expected = letters(&entry.id) + &letters(title);
                    // There may be the numbers of a list before it.
                    let before = head.strip_suffix(&expected);
                    let is_right = |own: &str| own.bytes().all(|byte| byte.is_ascii_digit());
                    assert!(
                        before.is_some_and(is_right),
                        "{text:?}: {head:?}, {expected:?}"
                    );
                }
            }
        }
        for own in split.rest.iter().filter(|own| own.kind == RestKind::Blank) {
            assert_eq!(text[own.range.clone()].trim_ascii(), "", "{text:?}");
        }
    }

    /// A small generator of numbers, the same on every run.
    struct Numbers(u64);

    impl Numbers {
        fn below(&mut self, most: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % most as u64) as usize
        }
    }

    #[test]
    fn every_line_is_in_one_piece_whatever_the_log_looks_like() {
        const PARTS: [&str; 62] = [
            "\n",
            "\n",
            "\n",
            "\n\n",
            "\r\n",
            "\r\n\r\n",
            "\r",
            "  ",
            "    ",
            "\t",
            " ",
            "# ",
            "## ",
            "### ",
            "#### ",
            "- ",
            "* ",
            "1. ",
            "10) ",
            "> ",
            "---\n",
            "***",
            "===\n",
            "```\n",
            "~~~\n",
            "`",
            "``",
            "**",
            "*",
            "_",
            "~~",
            "[",
            "](x.md)",
            "]",
            "[x]: y\n",
            "[^1]: ",
            "\\",
            "|",
            "| - |\n",
            "<!--",
            "-->",
            "<b>",
            "&amp;",
            "\u{feff}",
            "\u{a0}",
            "é",
            "\u{1b}",
            "D-001",
            "D-002. Title",
            "B-003: Title.",
            "E-004 ",
            "D-12",
            "d-001",
            "ADR-001",
            "D-001, D-002",
            "Title. Text",
            "e.g. this",
            "Open",
            "Closed",
            "Fixed",
            "**E-005. Title.** Text",
            "Date: 2026-12-24",
        ];
        let mut numbers = Numbers(0x9e37_79b9_7f4a_7c15);
        for _ in 0..4_000 {
            let length = numbers.below(30);
            let parts = (0..length).map(|_| PARTS[numbers.below(PARTS.len())]);
            assert_whole(&parts.collect::<String>());
        }
    }

    /// What is below an item is the same text without the spaces that put it there.
    #[test]
    fn the_text_of_an_item_loses_only_its_indent() {
        const LINES: [&str; 14] = [
            "\n",
            "\n",
            "text\n",
            "- x\n",
            "  y\n",
            "    code\n",
            "```\n",
            "      six\n",
            "> q\n",
            "1. n\n",
            "   o\n",
            "# h\n",
            "| a |\n",
            "a\tb\n",
        ];
        let mut numbers = Numbers(0x2545_f491_4f6c_dd1d);
        for _ in 0..1_000 {
            let marker = ["- ", "-   ", "1. ", "10) ", "- - "][numbers.below(5)];
            let length = numbers.below(8);
            let lines: Vec<_> = (0..length).map(|_| LINES[numbers.below(14)]).collect();
            let mut log = format!("{marker}**E-001. Title.**\n\n");
            for line in &lines {
                if *line != "\n" {
                    log.push_str(&" ".repeat(marker.len()));
                }
                log.push_str(line);
            }
            let expected = lines.concat();
            let start = expected.trim_start_matches('\n');
            let text = start.trim_end_matches('\n');
            let end = if text.is_empty() { "" } else { "\n" };
            assert_eq!(record(&log).1, format!("{text}{end}"), "{log:?}");
        }
    }

    #[test]
    fn tabs_before_the_text_of_an_item_keep_their_meaning() {
        for (log, expected) in [
            // A tab is the whole indent here, and all that follows stays.
            ("-\t**E-001. T.**\n\n\ta\n\n\t\tcode\n", "a\n\n\tcode\n"),
            // Here two of its four columns are, and the rest would make this code.
            ("- **E-001. T.**\n\n\ta\n\t- b\n", "  a\n  - b\n"),
            // It is code, and is still.
            ("- **E-001. T.**\n\n\t\tcode\n", "      code\n"),
            ("- **E-001. T.**\n\n  \tnot code\n", "  not code\n"),
            // Between fences, a tab is text.
            (
                "- **E-001. T.**\n\n  ```make\n  x:\n  \ty\n  ```\n",
                "```make\nx:\n\ty\n```\n",
            ),
            // So is one in the middle of a line.
            ("- **E-001. T.** a\tb\n  c\td\n", "a\tb\nc\td\n"),
        ] {
            assert_eq!(record(log).1, expected, "{log:?}");
        }
    }

    /// What it may not change is whether the text is a paragraph.
    #[test]
    fn a_paragraph_that_goes_on_after_the_title_has_no_indent() {
        for (log, expected) in [
            ("- **E-001. T.**\n        text\n  more\n", "text\nmore\n"),
            ("- **E-001. T.** text\nmore\n", "text\nmore\n"),
            ("- **E-001. T.**\\\n  text\n", "text\n"),
            (
                "-\n  **E-001. T.**\n\n  text\n\n      code\n",
                "text\n\n    code\n",
            ),
            ("- a\n\n  - **E-001. T.**\n\n    text\n", "text\n"),
        ] {
            assert_eq!(record(log).1, expected, "{log:?}");
        }
    }

    #[test]
    fn the_title_is_what_comes_after_the_id() {
        for (start, title) in [
            ("### D-012. Title", "Title"),
            ("### D-012: Title", "Title"),
            ("### D-012 - Title", "Title"),
            ("### D-012 -- Title", "Title"),
            ("### D-012 \u{2013} Title", "Title"),
            ("### D-012 Title", "Title"),
            ("### D-012-keep-it", "keep-it"),
            ("### D-012. Title.", "Title"),
            ("### D-012. Title ###", "Title"),
            ("### D-012. Why...", "Why..."),
            ("### D-012. A, B etc.", "A, B etc."),
            ("### D-012. Why?", "Why?"),
            ("### D-012. C: Use `a` and *b*", "C: Use `a` and *b*"),
            ("### D-012. `code`", "`code`"),
            ("### D-012 --force does nothing", "--force does nothing"),
            ("### D-012 .gitignore: ignored", ".gitignore: ignored"),
            ("### **D-012. Title**", "Title"),
            ("### **D-012**. Title", "Title"),
            ("### **D-012.** Title", "Title"),
            ("### **D-012. Title** (old)", "Title (old)"),
            ("### `D-012` Title", "Title"),
            ("### **`D-012`** Title", "Title"),
            ("### [D-012] Title", "Title"),
            ("### \\[D-012\\] Title", "Title"),
            ("### D-012. **Title**", "Title"),
            ("### D-012. ***Title***", "Title"),
            ("### D-012. D-004 was wrong", "D-004 was wrong"),
            ("### D-012 - D-004 was wrong", "D-004 was wrong"),
            ("D-012. Title\nin two lines\n===", "Title in two lines"),
        ] {
            let split = split(start);
            assert_eq!(split.entries.len(), 1, "{start:?}");
            let own = &split.entries[0];
            assert_eq!(own.id, "D-012", "{start:?}");
            assert_eq!(own.title.text, title, "{start:?}");
            assert_eq!(own.title.kind, TitleKind::Whole, "{start:?}");
            assert_eq!(own.body, [], "{start:?}");
        }
    }

    #[test]
    fn the_title_of_an_item_ends_where_its_bold_text_or_first_sentence_does() {
        for (item, title, text) in [
            ("**E-012. Title.** Text", "Title", "Text"),
            ("**E-012. Title** Text", "Title", "Text"),
            ("**E-012: Title:** Text", "Title", "Text"),
            ("**E-012. Title** - Text", "Title", "Text"),
            ("**E-012. Title**: Text", "Title", "Text"),
            ("**E-012. Title** -5 is less", "Title", "-5 is less"),
            ("__E-012. Title.__ Text", "Title", "Text"),
            ("**E-012**: **Title.** Text", "Title", "Text"),
            ("**E-012** **Title** \u{2014} Text", "Title", "Text"),
            ("**E-012**: Title. Text", "Title", "Text"),
            ("`E-012` Title. Text", "Title", "Text"),
            ("E-012: Title", "Title", ""),
            ("E-012: Title! Text. More", "Title!", "Text. More"),
            (
                "E-012: Files, e.g. images. Text",
                "Files, e.g. images",
                "Text",
            ),
            ("E-012: Files, e.g. PNG. Text", "Files, e.g. PNG", "Text"),
            (
                "E-012: Reads a.md `b. C` too. Text",
                "Reads a.md `b. C` too",
                "Text",
            ),
            (
                "E-012: **Note** that it fails. Text",
                "**Note** that it fails",
                "Text",
            ),
            ("E-012: Two\n  lines. Text", "Two lines", "Text"),
        ] {
            let mut expected = text.to_owned();
            if !text.is_empty() {
                expected.push('\n');
            }
            let found = record(&format!("- {item}\n"));
            assert_eq!(found, (title.to_owned(), expected), "{item:?}");
        }
    }

    #[test]
    fn a_title_that_cannot_be_kept_whole_is_in_the_text_too() {
        let long = "word ".repeat(60);
        let long = long.trim();
        for (own, title) in [
            ("[D-012](x.md). Title", "Title"),
            ("[D-012. Title](x.md)", "Title"),
            ("D-012. [Title](x.md)", "Title"),
            ("D-012. Use [this](x.md) `now`", "Use this `now`"),
            ("~~D-012. Title~~", "Title"),
            ("D-012. a\u{1b}[31mb\u{202e}", "a[31mb"),
            ("D-012. \u{202e}", "D-012"),
        ] {
            for (log, end) in [
                (format!("### {own}\n\nText.\n"), "\n\nText.\n"),
                (format!("### {own}\nText.\n"), "\n\nText.\n"),
                (format!("### {own}"), ""),
            ] {
                assert_eq!(record(&log), (title.to_owned(), format!("{own}{end}")));
                assert_eq!(split(&log).entries[0].title.kind, TitleKind::Changed);
            }
        }
        for start in ["### ", "- "] {
            let (title, text) = record(&format!("{start}D-012: {long}\n"));
            assert!(title.chars().count() <= LONGEST_TITLE, "{title:?}");
            assert!(title.ends_with("word\u{2026}"), "{title:?}");
            assert_eq!(text.trim(), format!("D-012: {long}"));
        }
    }

    #[test]
    fn what_is_not_quite_an_id_is_refused_with_the_reason() {
        for (start, reason) in [
            ("D-12. Title", "`D-12` is not an ID"),
            ("D-012a Title", "`D-012a` is not an ID"),
            ("D-012.5 Title", "`D-012.5` is not an ID"),
            ("B-737-800 lands", "`B-737-800` is not an ID"),
            ("d-012. Title", "the prefix is written `D`"),
        ] {
            for log in [
                format!("## {start}\n\nText.\n"),
                format!("- {start}\n\n  Text.\n"),
            ] {
                let split = split(&log);
                assert_eq!(split.entries.len(), 0, "{log:?}");
                let [rest] = &split.rest[..] else {
                    panic!("{log:?} is in several pieces");
                };
                let RestKind::Refused(own) = &rest.kind else {
                    panic!("{log:?} is not refused");
                };
                assert!(own.contains(reason), "{own:?}");
            }
        }
        for start in [
            "D-001, D-002: Title",
            "D-001 and B-002",
            "**D-001** / **D-002** x",
            "D-001 to D-050",
            "D-001 \u{2013} D-050",
        ] {
            // It may be the title of a section, so what is below it is read.
            let split = split(&format!(
                "## {start}\n\nText.\n\n- D-003. Title\n- {start}\n"
            ));
            let ids: Vec<_> = split.entries.iter().map(|own| &*own.id).collect();
            assert_eq!(ids, ["D-003"], "{start:?}");
            let is_refused = |own: &&Rest| match &own.kind {
                RestKind::Refused(reason) => reason.contains("at least one other ID"),
                _ => false,
            };
            let refused = split.rest.iter().filter(is_refused);
            let lines: Vec<_> = refused.map(|own| own.lines).collect();
            assert_eq!(lines, [(1, 1), (6, 6)], "{start:?}");
        }
        let digits = format!("## D-{}", "1".repeat(300));
        assert!(matches!(split(&digits).rest[0].kind, RestKind::Refused(_)));
    }

    #[test]
    fn a_mention_is_no_entry() {
        for text in [
            "## D-012's title",
            "## See D-012",
            "## XD-012 x",
            "> ### D-012. Title",
            "```\n### D-012. Title\n```",
            "    ### D-012. Title",
            "<!--\n### D-012. Title\n-->",
            "| D-012 | Title |\n| - | - |",
            "D-012. Title",
            "- [x]: y\n  D-012. Title",
            "- - > D-012. Title",
            "[^1]: x\n    - D-012. Title",
        ] {
            assert!(split(text).entries.is_empty(), "{text:?}");
            assert_whole(text);
        }
    }

    #[test]
    fn the_status_comes_from_the_nearest_heading_that_can_say_it() {
        for (above, own, expected) in [
            ("## Open", "D-001", Some("open")),
            ("## OPEN:", "D-001", Some("open")),
            ("## **Superseded**", "D-001", Some("superseded")),
            ("## Closed", "D-001", Some("accepted")),
            ("## Closed", "B-001", Some("fixed")),
            ("## Closed", "E-001", None),
            ("## Fixed", "B-001", Some("fixed")),
            ("## Fixed", "D-001", None),
            ("## Open questions", "D-001", None),
            // A section in one with a status.
            ("## Open\n### Storage", "D-001", Some("open")),
            ("## Open\n## Storage", "D-001", None),
            ("## Open\n### Fixed", "D-001", None),
            ("## Open\n### Closed", "E-001", None),
            // Nobody knows how these were closed.
            ("## Closed\n### Rejected", "D-001", None),
            ("## Closed\n### Withdrawn", "D-001", Some("withdrawn")),
            ("## Open\n#### B-002. x\n##### Fixed", "B-001", Some("open")),
            ("", "D-001", None),
        ] {
            for start in ["#### ", "- "] {
                let log = format!("{above}\n\n{start}{own}. Title\n");
                let split = split(&log);
                let Some(entry) = split.entries.iter().find(|entry| entry.id == own) else {
                    // An item in the entry before it.
                    continue;
                };
                assert_eq!(entry.status.as_deref(), expected, "{log:?}");
            }
        }
        // Next to the entries rather than above them.
        let split = split("## Open\n## D-001. x\n## D-002. y\n## Closed\n## D-003. z\n");
        let statuses: Vec<_> = split
            .entries
            .iter()
            .map(|own| own.status.as_deref())
            .collect();
        assert_eq!(statuses, [Some("open"), Some("open"), Some("accepted")]);
    }

    #[test]
    fn a_date_is_taken_only_from_the_one_line_that_clearly_has_it() {
        const DAY: Option<&str> = Some("2026-12-24");
        for (text, expected) in [
            ("2026-12-24", DAY),
            ("Date: 2026-12-24", DAY),
            ("**Date**: 2026-12-24", DAY),
            ("- **Date:** `2026-12-24`", DAY),
            ("- **Decided by**: overseer, 2026-12-24.", DAY),
            ("Decided on: 2026-12-24 ", DAY),
            ("Found: in CI (2026-12-24)", DAY),
            ("Date: 2026-12-24\n\nSince 2025-01-01.", DAY),
            ("Date: 2026-12-24\nReview: 2027-01-01", DAY),
            ("Date: 2026-12-24\nDecided: 2026-12-25", None),
            ("Decided: not before 2026-01-01, 2026-12-24", None),
            ("Date: 2026-13-24", None),
            ("Date: 24.12.2026", None),
            ("Findings, 2026-12-24: none", None),
            ("Review: 2026-12-24", None),
            ("It broke on 2026-12-24.", None),
            ("```\nDate: 2026-12-24\n```", None),
        ] {
            for eol in ["\n", "\r\n"] {
                let log = format!("### D-001. Title\n\n{text}\n").replace('\n', eol);
                assert_eq!(split(&log).entries[0].date.as_deref(), expected, "{log:?}");
            }
        }
        let item = "- **E-001. T.** Date: 2026-12-24\n";
        assert_eq!(split(item).entries[0].date.as_deref(), DAY);
    }
}
