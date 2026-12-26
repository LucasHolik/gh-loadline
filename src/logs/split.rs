//! Splits the text of a log into its entries and the lines that belong to none.
//! Every line is in exactly one of these.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;

use super::label::{Label, Labels, Start, Title, TitleKind};
use super::status::{self, Reader, Said};
use crate::block;
use crate::citations::ids_in;
use crate::config::RecordType;
use crate::frontmatter;
use crate::markdown::{Block, BlockKind, Outline};
use crate::records;
use crate::text::excerpt;

/// What people write before the day on which something was decided
/// or found. When it was fixed or is due is another matter.
const BEFORE_A_DATE: [&str; 10] = [
    "date", "dated", "decided", "accepted", "created", "recorded", "reported", "opened", "found",
    "added",
];

/// The name of a section that is no status, but may stand for one.
pub const CLOSED: &str = "closed";

/// A log in pieces, each list in the order of their places.
#[derive(Default)]
pub struct Split {
    pub entries: Vec<Entry>,
    pub rest: Vec<Rest>,
    /// IDs that no entry has. In an entry, only those that a line starts with are here.
    /// Each is here once, at the place that is most like an entry.
    pub strays: Vec<Stray>,
    /// Prefixes that no type has, but that headings and items start with as if they
    /// were those of IDs.
    pub unknown: BTreeMap<String, Unknown>,
    /// The same for IDs with too few digits, such as `KI-1`.
    pub short: BTreeMap<String, Unknown>,
    /// Entries and names of statuses that may be meant as text.
    pub underlined: Vec<Underlined>,
}

/// An entry, or a section with the name of a status, that is a heading only because of a
/// line such as `---` right below it, in a log that has others with marks before them. It
/// may be the last paragraph of an entry, above what was meant to separate it from the
/// next.
pub struct Underlined {
    pub is_entry: bool,
    /// The heading, with the line below it.
    pub range: Range<usize>,
    /// The first and the last of its lines, counting from 1.
    pub lines: (usize, usize),
    /// The marks that another one near it has, such as `###` or `-`, and its line.
    pub marks: String,
    pub other: usize,
}

/// What would become one record.
pub struct Entry {
    pub id: String,
    /// The position of its type in those of the config.
    pub record_type: usize,
    pub title: Title,
    /// From a line such as `Status: accepted` in it, or else from the headings above it.
    /// Nothing if neither says.
    pub status: Option<String>,
    /// Whatever in it looks like its status, which may be another.
    pub said: Vec<Said>,
    /// If it has no status, the headings above it, but for one in `misread`.
    pub above: Vec<Above>,
    /// The lines of the nearest section above it that may be meant as text, which may be
    /// why it has no status. See `RestKind::Underlined`.
    pub misread: Option<(usize, usize)>,
    /// The deepest level at which a heading right above it can give it one.
    pub section_level: u8,
    /// As `YYYY-MM-DD`.
    pub date: Option<String>,
    /// The text of the record, which may be empty.
    pub body: Vec<Part>,
    /// Its lines in the log, all of them whole.
    pub range: Range<usize>,
    /// The first and the last of them, counting from 1.
    pub lines: (usize, usize),
}

/// A heading above an entry, none of which gives it a status.
#[derive(Clone)]
pub struct Above {
    pub level: u8,
    /// Its text, and its line, counting from 1.
    pub text: Range<usize>,
    pub line: usize,
    /// Whether it is the title of the log.
    pub is_title: bool,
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
    /// The title of the log, or a heading that is only the name of a status.
    Heading,
    /// Any other heading, which says something that no record has.
    Section,
    /// The same, but only because of a line such as `---` right below it. It may be a
    /// paragraph above what was meant to separate two entries.
    Underlined,
    /// A line across the page.
    Rule,
    /// Loadline's own block for agents.
    OwnBlock,
    Text,
    /// Almost like an entry. This says why it is none, and is safe to print.
    Refused(String),
}

pub struct Stray {
    pub id: String,
    pub line: usize,
    pub likeness: Likeness,
    /// Where it is instead of at the start of an entry, such as `in a table`. Safe to
    /// print.
    pub place: String,
}

/// How much the place of an ID is like the start of an entry, the least first.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Likeness {
    Text,
    Item,
    Heading,
}

/// How often a prefix comes, with the first ID that has it.
pub struct Unknown {
    pub number: usize,
    pub id: String,
    pub line: usize,
}

/// A heading above entries, which may say what their status is.
struct Section {
    own: Above,
    name: status::Heading,
    /// Its lines, if it may be meant as text.
    misread: Option<(usize, usize)>,
}

/// A heading with everything below it, until something ends it.
struct Open<'t> {
    level: u8,
    /// Where its first line starts, and where the text below it does.
    start: usize,
    body: usize,
    /// Where the first heading below it is, which may be about something else.
    first_below: Option<usize>,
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
        above: Vec<Above>,
        misread: Option<(usize, usize)>,
        section_level: u8,
    },
    Refused(String),
}

struct Splitter<'t> {
    text: &'t str,
    types: &'t [RecordType],
    reader: Reader,
    outline: Outline,
    /// What a line of the log ends with.
    line_end: &'static str,
    sections: Vec<Section>,
    split: Split,
    /// Where each entry and each status starts that is not underlined, with the marks
    /// before it. A status in a section that has one itself is not here: below an
    /// underlined one it needs marks, because only two levels can be underlined.
    marked: [Vec<(usize, String)>; 2],
    /// Loadline's own block for agents, which is no part of any entry, until it is reached.
    own_block: Option<Range<usize>>,
    /// Where the last piece ends.
    cursor: usize,
    /// Where the lines end.
    ends: Vec<usize>,
}

impl Split {
    /// Where the first thing starts that may be meant as text. It may be why the entries
    /// from there on have no status.
    pub fn doubtful_from(&self) -> usize {
        let first = self.underlined.first();
        first.map_or(usize::MAX, |own| own.range.start)
    }

    pub fn new(text: &str, types: &[RecordType]) -> Self {
        let labels = Labels::new(types);
        let mut outline = Outline::parse(text);
        let blocks = std::mem::take(&mut outline.blocks);
        let mut splitter = Splitter {
            text,
            types,
            reader: Reader::new(types),
            outline,
            line_end: if text.contains("\r\n") { "\r\n" } else { "\n" },
            sections: Vec::new(),
            split: Self::default(),
            marked: Default::default(),
            own_block: None,
            cursor: 0,
            ends: text.match_indices('\n').map(|(end, _)| end).collect(),
        };
        let body = frontmatter::split(text).and_then(|document| document.body_start());
        if let Some(end) = body {
            splitter.add_rest(0..end, RestKind::Frontmatter);
        }
        // Further in, it would be a part of an item, or of what is around it.
        let start = splitter.cursor;
        let is_apart =
            |own: &Range<usize>| own.start >= start && text[own.start..].starts_with('<');
        splitter.own_block = block::range_in(text).filter(is_apart);
        splitter.read(&labels, &blocks);
        splitter.fill(text.len());
        splitter.find_strays(&blocks);
        splitter.compare_underlined(&labels, &blocks);
        splitter.split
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
            let is_before = |own: &mut Range<usize>| own.start <= block.range.start;
            if let Some(own) = self.own_block.take_if(is_before) {
                self.close(open.take(), blocks, own.start);
                self.add_own_block(own);
            }
            let own = self.split.rest.last();
            if own.is_some_and(|own| own.kind == RestKind::OwnBlock)
                && block.range.start < self.cursor
            {
                continue;
            }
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
            let mut refused = None;
            let content = match label {
                // Below another entry, one with a heading of its own elsewhere is only
                // mentioned, and so is that entry itself.
                Label::Entry(label)
                    if !is_below || !with_heading.contains(label.id) && !is_open(label.id) =>
                {
                    self.note_marks(block, true);
                    let status = self.status(level, label.record_type);
                    Some(Content::Entry {
                        misread: self.misread(),
                        above: self.above(&status),
                        status,
                        // A deeper one would be a part of the entry above.
                        section_level: open.as_ref().map_or(level, |own| own.level.min(level)),
                        block: position,
                        label,
                    })
                }
                _ if is_below => {
                    let open = open.as_mut();
                    open.map(|own| own.first_below.get_or_insert(block.range.start));
                    continue;
                }
                Label::Refused(reason) => Some(Content::Refused(reason)),
                // What is below it may be entries.
                Label::Several(reason) => {
                    refused = Some(RestKind::Refused(reason));
                    None
                }
                Label::Unknown(id) | Label::Short(id) => {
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
                    first_below: None,
                    content,
                    rules: Vec::new(),
                });
            } else {
                self.sections.retain(|above| above.own.level < level);
                let mut section = Section {
                    own: Above {
                        level,
                        text: block.text.clone(),
                        line: self.line_at(block.text.start),
                        is_title: false,
                    },
                    name: self.reader.heading(&self.text[block.text.clone()]),
                    misread: None,
                };
                let is_within = self.sections.iter().any(|own| self.is_status(&own.name));
                let is_underlined = self.is_underlined(block);
                if self.is_status(&section.name) && (is_underlined || !is_within) {
                    self.note_marks(block, false);
                }
                let kind = refused.unwrap_or_else(|| self.kind_of(&section, block, own.start));
                section.own.is_title = kind == RestKind::Heading && !self.is_status(&section.name);
                if is_underlined && kind != RestKind::Heading {
                    section.misread = Some(self.numbers(&own));
                }
                self.sections.push(section);
                self.add_rest(own, kind);
            }
        }
        if let Some(own) = self.own_block.take() {
            self.close(open.take(), blocks, own.start);
            self.add_own_block(own);
        }
        self.close(open, blocks, self.text.len());
    }

    fn add_own_block(&mut self, range: Range<usize>) {
        self.add_rest(range, RestKind::OwnBlock);
        // Its heading ends the sections above it.
        self.sections.clear();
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
                self.note_marks(block, true);
                let range = self.whole_lines(&block.range);
                let (title, after) = label.title(self.text, block);
                let said = self.said(block.text.start..after, after..range.end);
                let is_whole = title.kind != TitleKind::Changed;
                let after = if is_whole { after } else { block.text.start };
                let indent = self.indent(block);
                let own_status = self.own_status(after..range.end, indent, label.record_type);
                let status = own_status.or_else(|| self.status(u8::MAX, label.record_type));
                self.add_entry(Entry {
                    id: label.id.to_owned(),
                    record_type: label.record_type,
                    title,
                    misread: self.misread(),
                    said,
                    above: self.above(&status),
                    status,
                    section_level: u8::MAX,
                    date: self.date(after..range.end, indent),
                    body: self.without_indent(block, indent, after, range.end),
                    lines: self.numbers(&range),
                    range,
                });
            }
            Label::Refused(reason) | Label::Several(reason) => {
                self.add_rest(self.whole_lines(&block.range), RestKind::Refused(reason));
            }
            Label::Unknown(id) | Label::Short(id) => self.add_unknown(id, block),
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
        let (label, block, status, above, misread, section_level) = match open.content {
            Content::Refused(reason) => return self.add_rest(range, RestKind::Refused(reason)),
            Content::Entry {
                label,
                block,
                status,
                above,
                misread,
                section_level,
            } => (label, &blocks[block], status, above, misread, section_level),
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
        let about_it = open.body..open.first_below.unwrap_or(end);
        let own_status = self.own_status(about_it.clone(), 0, label.record_type);
        self.add_entry(Entry {
            id: label.id.to_owned(),
            record_type: label.record_type,
            title,
            above: if own_status.is_some() {
                Vec::new()
            } else {
                above
            },
            status: own_status.or(status),
            said: self.said(block.text.clone(), open.body..end),
            misread,
            section_level,
            date: self.date(about_it, 0),
            body,
            lines: self.numbers(&range),
            range,
        });
    }

    fn add_entry(&mut self, entry: Entry) {
        self.fill(entry.range.start);
        self.cursor = entry.range.end;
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
        let (prefix, number) = id.split_once('-').unwrap_or_default();
        let line = self.line_at(block.text.start);
        let unknown = if number.len() < records::FEWEST_DIGITS {
            &mut self.split.short
        } else {
            &mut self.split.unknown
        };
        if let Some(known) = unknown.get_mut(prefix) {
            known.number += 1;
            return;
        }
        let first = Unknown {
            number: 1,
            id: id.to_owned(),
            line,
        };
        unknown.insert(prefix.to_owned(), first);
    }

    /// The status that the headings above an entry of this level give it.
    fn status(&mut self, level: u8, record_type: usize) -> Option<String> {
        // Many logs have their entries at the level of the sections.
        self.sections.retain(|own| own.own.level <= level);
        let own_type = &self.types[record_type];
        for (steps, section) in self.sections.iter().rev().enumerate() {
            let mut own = own_type.statuses.iter().map(|(_, own)| own);
            if let Some(status) = own.find(|own| section.name.names(own)) {
                return Some(status.clone());
            }
            let closed = match own_type.name.as_str() {
                "decision" => "accepted",
                "bug" => "fixed",
                _ => "",
            };
            let is_closed = section.name.names(CLOSED);
            // A heading in between may say how it was closed.
            if is_closed && steps == 0 && own_type.group_of(closed).is_some() {
                return Some(closed.to_owned());
            }
            // One that means something else must not be passed over.
            if self.is_status(&section.name) {
                return None;
            }
        }
        None
    }

    /// The status that an entry of this type gives itself, if exactly one of its lines
    /// clearly does. The range and the column are those for `date`.
    fn own_status(&self, range: Range<usize>, indent: usize, record_type: usize) -> Option<String> {
        let own = self.lines_about_it(range, indent, |line, _| status::stated(line));
        let [words] = &own[..] else {
            return None;
        };
        let mut statuses = self.types[record_type].statuses.iter();
        let found = statuses.find(|(_, own)| status::is_same(own, words));
        found.map(|(_, own)| own.clone())
    }

    /// Whatever in an entry looks like its status, in its title and in its lines after that.
    /// What is in code or in a comment is about something else.
    fn said(&self, title: Range<usize>, lines: Range<usize>) -> Vec<Said> {
        let mut start = lines.start;
        let lines = self.text[lines].split_inclusive('\n');
        let lines = lines.filter(|line| {
            let own = start;
            start += line.len();
            // There may be very many blank ones, and it takes time to look for each.
            line.trim().is_empty()
                || !matches!(
                    self.outline.set_apart(own),
                    Some("in code" | "in a comment")
                )
        });
        self.reader.said(&self.text[title], lines)
    }

    /// The headings above an entry without a status, but for those in `misread`.
    fn above(&self, status: &Option<String>) -> Vec<Above> {
        if status.is_some() {
            return Vec::new();
        }
        let all = self.sections.iter().filter(|own| own.misread.is_none());
        all.map(|own| own.own.clone()).collect()
    }

    /// Whether the name of a section is that of a status of any type.
    fn is_status(&self, name: &status::Heading) -> bool {
        let mut all = self.types.iter().flat_map(|own| &own.statuses);
        name.names(CLOSED) || all.any(|(_, own)| name.names(own))
    }

    /// The lines of the nearest of the sections above an entry that may be meant as text.
    fn misread(&self) -> Option<(usize, usize)> {
        self.sections.iter().rev().find_map(|own| own.misread)
    }

    /// What a heading that is no entry is, given where its lines start.
    fn kind_of(&self, section: &Section, block: &Block, start: usize) -> RestKind {
        let is_first = || {
            let mut before = self.split.rest.iter().map(|own| &own.kind);
            self.split.entries.is_empty()
                && before.all(|own| matches!(own, RestKind::Blank | RestKind::Frontmatter))
                && self.text[self.cursor..start].trim_ascii().is_empty()
        };
        let is_line = !self.text[block.text.clone()].contains(['\n', '\r']);
        // A year in brackets is in no record.
        let is_only_status = self.is_status(&section.name) && !section.name.has_brackets;
        if is_only_status || section.own.level == 1 && is_line && is_first() {
            return RestKind::Heading;
        }
        if self.is_underlined(block) {
            RestKind::Underlined
        } else {
            RestKind::Section
        }
    }

    /// Whether something is a heading because of the line below it. Any other is one line.
    fn is_underlined(&self, block: &Block) -> bool {
        let own = self.text[block.range.clone()].trim_ascii();
        matches!(block.kind, BlockKind::Heading(_)) && own.contains(['\n', '\r'])
    }

    /// Notes how an entry or a status starts, to compare it with the others.
    fn note_marks(&mut self, block: &Block, is_entry: bool) {
        let range = self.whole_lines(&block.range);
        if self.is_underlined(block) {
            self.split.underlined.push(Underlined {
                is_entry,
                lines: self.numbers(&range),
                range,
                marks: String::new(),
                other: 0,
            });
            return;
        }
        self.marked[usize::from(is_entry)].push((range.start, block.marks()));
    }

    /// Finds the last one with marks before each that is underlined, or the first after
    /// it. Where there is none, it is how this log is written.
    fn compare_underlined(&mut self, labels: &Labels, blocks: &[Block]) {
        let mut underlined = std::mem::take(&mut self.split.underlined);
        // The only entry may have hidden the real one, which has the same ID. With more of
        // them, that is what a list of all entries looks like.
        let mut entries = underlined.iter().filter(|own| own.is_entry);
        if self.marked[1].is_empty()
            && let (Some(only), None) = (entries.next(), entries.next())
            && let mut entries = self.split.entries.iter()
            && let Some(entry) = entries.find(|own| own.range.start == only.range.start)
        {
            let has_id = |own: &&Block| match labels.read(self.text, own) {
                Label::Entry(label) => label.id == entry.id && !self.is_underlined(own),
                _ => false,
            };
            let mut blocks = blocks.iter().filter(|own| own.kind != BlockKind::Rule);
            let real = blocks.find(has_id);
            self.marked[1].extend(real.map(|own| (own.range.start, own.marks())));
        }
        underlined.retain_mut(|own| {
            let marked = &self.marked[usize::from(own.is_entry)];
            let before = marked.partition_point(|(start, _)| *start < own.range.start);
            let Some((start, marks)) = marked.get(before.saturating_sub(1)) else {
                return false;
            };
            own.marks.clone_from(marks);
            own.other = self.line_at(*start);
            true
        });
        self.split.underlined = underlined;
    }

    /// The date of an entry, if exactly one of its lines clearly has it. The range is
    /// the text that is about all of it, which starts at a column. What is further in,
    /// in code or in HTML may be about something else.
    fn date(&self, range: Range<usize>, indent: usize) -> Option<String> {
        let mut dates = self.lines_about_it(range, indent, date_in);
        dates.pop().filter(|_| dates.is_empty())
    }

    /// What the lines that are about all of an entry say, as `date` describes them. `read`
    /// gets each with whether it is the first that has text.
    fn lines_about_it<T>(
        &self,
        range: Range<usize>,
        indent: usize,
        read: impl Fn(&str, bool) -> Option<T>,
    ) -> Vec<T> {
        let mut start = range.start;
        let first_text = range.end - self.text[range.clone()].trim_ascii_start().len();
        let lines = self.text[range].split_inclusive('\n').filter_map(|line| {
            let own = start;
            start += line.len();
            let is_first = (own..start).contains(&first_text);
            let spaces = line.len() - line.trim_start_matches([' ', '\t']).len();
            let is_about_it =
                || columns(&line[..spaces]) <= indent && self.outline.set_apart(own).is_none();
            read(line, is_first).filter(|_| is_about_it())
        });
        lines.collect()
    }

    /// The column at which the text of an item starts.
    fn indent(&self, block: &Block) -> usize {
        let line_start = self.line_start(block.text.start);
        let marker = &self.text[line_start..block.text.start];
        // A paragraph that starts below its marker does not show how wide that is.
        let is_below = block.range.start < line_start;
        if is_below {
            let marker_start = self.line_start(block.range.start);
            let line = &self.text[marker_start..line_start];
            columns(line.trim_ascii_end()) + 1
        } else {
            columns(marker)
        }
    }

    /// The text of an item from a place on, without the spaces that only make it a part
    /// of the item. What they would do to the rest, tabs included, stays the same.
    fn without_indent(&self, block: &Block, indent: usize, start: usize, end: usize) -> Vec<Part> {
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

    /// Finds the IDs that no entry has. Outside entries, any of them may have been meant
    /// as one, above all in a heading, which a list of all entries may come before.
    fn find_strays(&mut self, blocks: &[Block]) {
        let Split { entries, rest, .. } = &self.split;
        let known: HashSet<&str> = entries.iter().map(|own| own.id.as_str()).collect();
        let prefixes = self.types.iter().map(|own| own.prefix.clone()).collect();
        // With their places.
        let mut strays: HashMap<&str, (usize, Stray)> = HashMap::new();
        for (place, id) in ids_in(self.text, &prefixes) {
            if known.contains(id) {
                continue;
            }
            let block = block_at(blocks, place);
            let before = entries.partition_point(|own| own.range.start <= place);
            let entry = entries[..before].last().filter(|own| place < own.range.end);
            let likeness = match block.filter(|_| entry.is_none()).map(|own| own.kind) {
                Some(BlockKind::Heading(_)) => Likeness::Heading,
                Some(_) => Likeness::Item,
                None => Likeness::Text,
            };
            let found = strays.get(id);
            if found.is_some_and(|(_, own)| own.likeness >= likeness) {
                continue;
            }
            let line = self.line_at(place);
            let words = if let Some(entry) = entry {
                if !starts_line(&self.text[..place]) {
                    continue;
                }
                format!("in the text of {}", excerpt(&entry.id))
            } else {
                let before = rest.partition_point(|own| own.range.start <= place);
                let own = rest[..before].last();
                let refused = own.filter(|own| matches!(own.kind, RestKind::Refused(_)));
                match refused.map(|own| own.lines.0) {
                    // The reason is with all of the line.
                    Some(first) if first == line => continue,
                    Some(first) => format!("below line {first}, which is not split"),
                    None => self.explain_place(place, block).to_owned(),
                }
            };
            let stray = Stray {
                id: id.to_owned(),
                line,
                likeness,
                place: words,
            };
            strays.insert(id, (place, stray));
        }
        let mut strays: Vec<_> = strays.into_values().collect();
        strays.sort_by_key(|(place, _)| *place);
        self.split.strays = strays.into_iter().map(|(_, own)| own).collect();
    }

    /// Where an ID is that starts no entry, and is not in one, given the block whose
    /// text has it.
    fn explain_place(&self, place: usize, block: Option<&Block>) -> &'static str {
        if let Some(own) = self.outline.set_apart(place) {
            return own;
        }
        let Some(block) = block else {
            return "not at the start of a heading or an item";
        };
        let marks = &self.text[block.text.start..place];
        // Such as `D-012's title`. More marks than these are something too.
        if marks.len() < 10 && marks.chars().all(|own| "*_`~[(\\ ".contains(own)) {
            return "without a title right after it";
        }
        match block.kind {
            BlockKind::Item => "after something else in an item",
            _ => "after something else in a heading",
        }
    }

    /// The first and the last line of a range, which must not be empty.
    fn numbers(&self, range: &Range<usize>) -> (usize, usize) {
        (self.line_at(range.start), self.line_at(range.end - 1))
    }

    /// The line of a place, counting from 1.
    fn line_at(&self, place: usize) -> usize {
        self.ends.partition_point(|&end| end < place) + 1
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

impl Entry {
    /// What looks like its status, but does not say the one that it has.
    pub fn says_else(&self) -> impl Iterator<Item = &Said> {
        let own = self.status.as_deref();
        let is_own = move |said: &Said| own.is_some_and(|own| said.agrees_with(own));
        self.said.iter().filter(move |said| !is_own(said))
    }
}

impl Block {
    /// What an entry like this starts with.
    fn marks(&self) -> String {
        match self.kind {
            BlockKind::Heading(level) => "#".repeat(level.into()),
            _ => "-".to_owned(),
        }
    }
}

/// The heading or item whose text has this place.
fn block_at(blocks: &[Block], place: usize) -> Option<&Block> {
    let before = blocks.partition_point(|own| own.text.start <= place);
    blocks[..before].last().filter(|own| place < own.text.end)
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

/// Whether an ID in an entry starts a line, given all text before it, but for marks, the
/// number of an item or the box of a task. After only spaces, a paragraph goes on.
fn starts_line(before: &str) -> bool {
    let is_break = |own: char| own == '\n' || own == '\r';
    let is_mark = |own: char| !own.is_alphanumeric() && !is_break(own);
    let own = before.trim_end_matches(is_mark);
    let own = own
        .strip_suffix(['x', 'X'])
        .map_or(own, |start| if start.ends_with('[') { start } else { own });
    let own = own.trim_end_matches(|own: char| is_mark(own) || own.is_ascii_digit());
    own.ends_with(is_break) && !before.trim_end_matches([' ', '\t']).ends_with(is_break)
}

/// The date in a line that says when something was decided or found, and nothing else:
/// `Date: 2026-12-24`, `**Decided on**: 2026-12-24` or `Decided by: us, 2026-12-24.`
/// With any other words, it may be when something ends or is due. A date alone says so
/// little that only the first line of an entry may be one.
fn date_in(line: &str, is_first: bool) -> Option<String> {
    let line = line.replace(['*', '_', '`'], "");
    let line = line.trim();
    let line = line.strip_prefix(['-', '+']).unwrap_or(line).trim_start();
    let line = line.strip_suffix('.').unwrap_or(line);
    let Some((label, value)) = line.split_once(':') else {
        return (is_first && records::is_date(line)).then(|| line.to_owned());
    };
    let label = label.trim().to_lowercase();
    let (word, day) = if let Some(word) = label.strip_suffix(" by") {
        // Without a name, as in `Added by: 2026-12-24`, it is a deadline. A number may
        // be that of a version, or another date.
        let (name, day) = match value.trim_end().strip_suffix(')') {
            Some(value) => value.rsplit_once('(')?,
            None => value.rsplit_once(',')?,
        };
        let is_name = name.contains(char::is_alphabetic) && !name.contains(char::is_numeric);
        (word, is_name.then_some(day)?)
    } else {
        (label.strip_suffix(" on").unwrap_or(&label), value)
    };
    let day = day.trim();
    (BEFORE_A_DATE.contains(&word) && records::is_date(day)).then(|| day.to_owned())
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
        const PARTS: [&str; 69] = [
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
            "<!-- loadline start -->\n",
            "<!-- loadline end -->\n",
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
            "[ ] ",
            "[x] ",
            "\"",
            "\u{201c}",
            "etc. ",
        ];
        let mut numbers = Numbers(0x9e37_79b9_7f4a_7c15);
        for _ in 0..4_000 {
            let length = numbers.below(30);
            let parts = (0..length).map(|_| PARTS[numbers.below(PARTS.len())]);
            assert_whole(&parts.collect::<String>());
        }
    }

    /// Few of the texts above have a whole block, so all of these do.
    #[test]
    fn the_block_of_loadline_is_a_piece_of_its_own() {
        const PARTS: [&str; 16] = [
            "\n",
            "\n\n",
            "\r\n",
            "# D-001. A\n",
            "### D-002. B\n",
            "## Open\n",
            "- D-003: C\n",
            "- a\n  - D-004: D\n",
            "  text\n",
            "text\n",
            "> quote\n",
            "D-005. E\n---\n",
            "---\n",
            "```\ncode\n```\n",
            "## D-12\n",
            "| a |\n",
        ];
        let mut numbers = Numbers(0x6a09_e667_f3bc_c908);
        let mut some = || -> String {
            let length = numbers.below(6);
            let parts = (0..length).map(|_| PARTS[numbers.below(PARTS.len())]);
            parts.collect()
        };
        for _ in 0..1_000 {
            let block = format!(
                "<!-- loadline start -->\n{}\n<!-- loadline end -->\n",
                some()
            );
            let text = format!("# Log\n\n{}\n{block}{}", some(), some());
            assert_whole(&text);
            let split = split(&text);
            let own = split.rest.iter().find(|own| own.kind == RestKind::OwnBlock);
            let own = own.map(|own| &text[own.range.clone()]);
            assert_eq!(own.map(str::trim_end), Some(block.trim_end()), "{text:?}");
        }
        // It is a part of what is around it.
        for text in [
            "---\n\n<!-- loadline start -->\n\n---\n\n<!-- loadline end -->\n",
            "- D-001: A\n  <!-- loadline start -->\n  <!-- loadline end -->\n",
        ] {
            assert_whole(text);
            let split = split(text);
            let mut rest = split.rest.iter();
            assert!(rest.all(|own| own.kind != RestKind::OwnBlock), "{text:?}");
        }
        // What was above the block says nothing about what comes after its heading.
        let log = "## Open\n\n### D-001. A\n\n<!-- loadline start -->\n<!-- loadline end -->\n\n\
                   ### D-002. B\n";
        let split = split(log);
        let statuses = split.entries.iter().map(|own| own.status.as_deref());
        assert_eq!(statuses.collect::<Vec<_>>(), [Some("open"), None]);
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
            ("### D-012 D-004 was wrong", "D-004 was wrong"),
            ("### D-012. A.", "A"),
            ("### D-012. A, e.g.", "A, e.g."),
            ("### D-012. Read `a.md`.", "Read `a.md`"),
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
            ("**E-012. A.**", "A", ""),
            ("**E-012. A.** Text", "A", "Text"),
            ("E-012: Dr. Smith. Text", "Dr. Smith", "Text"),
            (
                "E-012: Bug no. 5 is back. Text",
                "Bug no. 5 is back",
                "Text",
            ),
            ("E-012: See (fig. 3). Text", "See (fig. 3)", "Text"),
            (
                "E-012: See [\u{201c}fig. 3. Text",
                "See [\u{201c}fig. 3",
                "Text",
            ),
            ("E-012: Reads a.md. Text", "Reads a.md", "Text"),
            (
                "E-012: Says \"a. B\" now. Text",
                "Says \"a. B\" now",
                "Text",
            ),
            (
                "E-012: Says \u{201c}a. B\u{201d} now. Text",
                "Says \u{201c}a. B\u{201d} now",
                "Text",
            ),
            ("E-012: Over 5\" wide. Text", "Over 5\" wide", "Text"),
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

    /// Nobody can tell whether a ticked entry is fixed, decided or handled.
    #[test]
    fn an_item_with_a_box_to_tick_is_an_entry_that_keeps_it() {
        for own in ["[ ]", "[x]", "[X]"] {
            for start in ["- ", "1. ", "- a\n  - "] {
                let log = format!("{start}{own} **B-001**: Crash\n");
                let expected = format!("{own} **B-001**: Crash\n");
                assert_eq!(record(&log), ("Crash".to_owned(), expected));
                let split = split(&log);
                assert_eq!(split.entries[0].title.kind, TitleKind::Changed);
                assert_eq!(split.entries[0].status, None);
                assert_whole(&log);
            }
        }
        for text in [
            "- [y] B-001: a",
            "- [x]B-001: a",
            "### [x] B-001. a",
            "- [ ]",
        ] {
            assert!(split(text).entries.is_empty(), "{text:?}");
        }
    }

    /// The lines and IDs that no entry has, with where they are.
    fn strays(text: &str) -> Vec<(usize, String, String)> {
        let strays = split(text).strays.into_iter();
        strays.map(|own| (own.line, own.id, own.place)).collect()
    }

    #[test]
    fn an_id_outside_entries_is_named_with_where_it_is() {
        const HEADING: &str = "after something else in a heading";
        const ITEM: &str = "after something else in an item";
        const TEXT: &str = "not at the start of a heading or an item";
        const MENTION: &str = "without a title right after it";
        for (text, line, place) in [
            ("### Decision D-004: Fourth", 1, HEADING),
            ("### <a id=\"d-004\"></a>D-004. Fourth", 1, HEADING),
            ("### [2024-01-02] D-004: Fourth", 1, HEADING),
            ("### \u{1f41b} D-004. Fourth", 1, HEADING),
            ("Four, or\nD-004. Fourth\n===", 2, HEADING),
            ("- Fixed D-004 by hand", 1, ITEM),
            ("- \u{1f41b} **D-004**: x", 1, ITEM),
            ("- a\n  - b\n    c D-004", 3, ITEM),
            ("## **D-004's** title", 1, MENTION),
            ("- D-004/5", 1, MENTION),
            ("- D-004\n  Title", 1, MENTION),
            ("**D-004. Fourth**\n\nText.", 1, TEXT),
            ("- a\n\n  D-004", 3, TEXT),
            ("See a, D-004 and b.", 1, TEXT),
            ("| ID |\n| - |\n| D-004 |", 3, "in a table"),
            ("a\n\n> - see\n> - D-004: a", 4, "in a quote"),
            ("> ```\n> D-004\n> ```", 2, "in a quote"),
            ("```\n### D-004. a\n```", 2, "in code"),
            ("- a\n\n      D-004", 3, "in code"),
            ("<details>\n<summary>D-004. Use X</summary>", 2, "in HTML"),
            (
                "## B-52 module\n\n- D-004: x",
                3,
                "below line 1, which is not split",
            ),
            (
                "- D-12: a\n  - D-004: x",
                2,
                "below line 1, which is not split",
            ),
        ] {
            let expected = (line, "D-004".to_owned(), place.to_owned());
            assert_eq!(strays(text), [expected], "{text:?}");
        }
        for text in [
            // A type that is not known, and what is no ID at all.
            "See X-004, d-004, D-04, XD-004 and B-737-800.",
            // The reason for the whole line names them.
            "- D-001, D-002: x",
            "## D-12 and D-013",
            "D-001 is below.\n\n### D-001. A",
        ] {
            assert_eq!(strays(text), [], "{text:?}");
        }
        assert_eq!(strays("D-001, D-002\n\nD-001").len(), 2);
    }

    /// A list of all entries, or the text of another, may come before the heading that
    /// has to be corrected.
    #[test]
    fn an_id_is_named_where_it_is_most_like_an_entry() {
        const HEADING: &str = "after something else in a heading";
        const ITEM: &str = "after something else in an item";
        for (text, line, place) in [
            (
                "| ID |\n| - |\n| D-004 |\n\n- See D-004\n\n### A D-004\n### B D-004",
                7,
                HEADING,
            ),
            ("See D-004.\n\n- See D-004\n- Or D-004\n\nD-004", 3, ITEM),
            (
                "See D-004.\n\n```\n# D-004\n```",
                1,
                "not at the start of a heading or an item",
            ),
            (
                "### D-001. A\n- D-004 replaces it\n### A D-004. B",
                3,
                HEADING,
            ),
            (
                "### D-001. A\n- D-004 replaces it\n## B\n- A D-004",
                4,
                ITEM,
            ),
            // Not one in an entry, where no heading is more than text.
            (
                "See D-004.\n### D-001. A\n#### A D-004",
                1,
                "not at the start of a heading or an item",
            ),
            ("### A D-004\n### D-001. A\n- D-004: x", 1, HEADING),
            (
                "D-004\n## B-52 module\n### A D-004",
                3,
                "below line 2, which is not split",
            ),
        ] {
            let expected = (line, "D-004".to_owned(), place.to_owned());
            assert_eq!(strays(text), [expected], "{text:?}");
        }
        // They are still in the order of their lines.
        let found = strays("D-004, D-005\n\n### A D-005\n\nD-006\n\n### A D-004\n");
        let lines: Vec<_> = found.iter().map(|own| (own.0, &*own.1)).collect();
        assert_eq!(lines, [(3, "D-005"), (5, "D-006"), (7, "D-004")]);
    }

    /// The text of an entry may cite others anywhere.
    #[test]
    fn an_id_in_an_entry_is_named_only_if_it_starts_a_line_with_a_mark() {
        for (line, is_named) in [
            ("- D-004: a", true),
            ("- [x] D-004: a", true),
            ("  12. **D-004** a", true),
            ("| D-004 | a |", true),
            ("> D-004. a", true),
            ("#### **D-004's** title", true),
            ("see\nD-004 for it", false),
            ("see\n  D-004 for it", false),
            ("- see D-004", false),
            ("- x D-004", false),
            ("| a | D-004 |", false),
        ] {
            for eol in ["\n", "\r\n"] {
                let log = format!("### D-001. A\n\n{line}\n").replace('\n', eol);
                let expected = (3, "D-004".to_owned(), "in the text of D-001".to_owned());
                let expected = is_named.then_some(expected);
                assert_eq!(strays(&log).into_iter().next(), expected, "{log:?}");
            }
        }
    }

    #[test]
    fn a_heading_in_an_entry_that_repeats_its_id_is_a_part_of_it() {
        let log = "### D-001. A\n#### D-002. B\n##### D-002 in detail\n";
        let split = split(log);
        let found: Vec<_> = split
            .entries
            .iter()
            .map(|own| (&*own.id, own.lines))
            .collect();
        assert_eq!(found, [("D-001", (1, 1)), ("D-002", (2, 3))]);
    }

    #[test]
    fn what_is_not_quite_an_id_is_refused_with_the_reason() {
        for (start, reason) in [
            ("D-12. Title", "`D-12` is not an ID"),
            ("D-012a Title", "`D-012a` is not an ID"),
            ("D-012.5 Title", "`D-012.5` is not an ID"),
            ("D-012_5 Title", "`D-012_5` is not an ID"),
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
            "D-001 or B-002",
            "**D-001** and **D-002**: x",
            "**D-001** / **D-002** x",
            "D-001 to D-050",
            "D-001 \u{2013} D-050",
            "D-001 -- D-050",
            "D-001 & `D-002`: x",
            "D-001; D-002 x",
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
            "## D-012... or not",
            "## D-012..D-050 x",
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
            ("Decided on: 2026-12-24", DAY),
            ("Found by: Ann, Bob (2026-12-24)", DAY),
            ("Date: 2026-12-24\n\nSince 2025-01-01.", DAY),
            ("Date: 2026-12-24\nReview: 2027-01-01", DAY),
            ("Date: 2026-12-24\nDecided: 2026-12-25", None),
            ("2026-12-24\n\nText.\n\n2027-01-01", DAY),
            ("Date: 2026-12-24\n\n#### Review\n\nDate: 2027-01-01", DAY),
            ("Decided by: not before 2026-01-01, 2026-12-24", None),
            // When something ends or is due.
            ("Date fixed: 2026-12-24", None),
            ("Date due: 2026-12-24", None),
            ("Date of next review: 2026-12-24", None),
            ("Date superseded: 2026-12-24", None),
            ("Decided: revisit on 2026-12-24", None),
            ("Accepted risk: expires 2026-12-24", None),
            ("Added to the backlog: review by 2026-12-24", None),
            ("Found a workaround: works until 2026-12-24", None),
            ("Accepted: for now, 2026-12-24", None),
            ("Accepted: until the review (2026-12-24)", None),
            ("Added by: 2026-12-24", None),
            ("Added by: , 2026-12-24", None),
            ("Accepted by: Ann, until 2026-12-24", None),
            ("Accepted by: Ann (until 2026-12-24)", None),
            // The day of the release, or its name.
            ("Found in: 1.2 (2026-12-24)", None),
            ("Found in: 2026-12-24", None),
            ("Found by: users of 1.2, 2026-12-24", None),
            // A line that goes on, or that is about something else.
            ("It works until\n2026-12-24", None),
            ("Next review:\n\n2026-12-24", None),
            ("#### Review\n\nDate: 2026-12-24", None),
            ("Date: 2026-13-24", None),
            ("Date: 24.12.2026", None),
            ("Findings, 2026-12-24: none", None),
            ("Review: 2026-12-24", None),
            ("It broke on 2026-12-24.", None),
            ("```\nDate: 2026-12-24\n```", None),
            ("Text.\n\n    Date: 2026-12-24", None),
            ("<!--\nDate: 2026-12-24\n-->", None),
            ("Text <!--\nDate: 2026-12-24\n--> goes on.", None),
            ("> Next review\nDate: 2026-12-24", None),
            ("- Next review:\n  - Date: 2026-12-24", None),
            ("- Next review:\n\n  Date: 2026-12-24", None),
            ("Date: 2026-12-24\n- Review:\n  - Date: 2027-01-01", DAY),
        ] {
            for eol in ["\n", "\r\n"] {
                let log = format!("### D-001. Title\n\n{text}\n").replace('\n', eol);
                assert_eq!(split(&log).entries[0].date.as_deref(), expected, "{log:?}");
            }
        }
        // The text of an item starts further in.
        for (item, expected) in [
            ("- **E-001. T.** Date: 2026-12-24", DAY),
            ("- **E-001. T.**\n  Date: 2026-12-24", DAY),
            ("- **E-001. T.** Text.\n\n  - Date: 2026-12-24", DAY),
            ("10. **E-001. T.** Text.\n\n    Date: 2026-12-24", DAY),
            ("-\t**E-001. T.** Text.\n\n\tDate: 2026-12-24", DAY),
            ("- **E-001. T.**\n  - Review:\n    - Date: 2026-12-24", None),
            ("- **E-001. T.**\n\n      Date: 2026-12-24", None),
        ] {
            assert_eq!(split(item).entries[0].date.as_deref(), expected, "{item:?}");
        }
    }
}
