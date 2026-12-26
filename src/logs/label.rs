//! Reads how an entry of a log starts: its ID, what separates that from the title, and
//! the title, with any marks of Markdown around them.

use std::collections::HashMap;
use std::ops::Range;

use crate::config::RecordType;
use crate::frontmatter::{self, Content};
use crate::markdown::{Block, BlockKind, Span, SpanKind};
use crate::new::LONGEST_TITLE;
use crate::records::FEWEST_DIGITS;
use crate::text::{excerpt, is_unsafe};

/// Words with a full stop that ends no sentence, in lower case. Single letters, as in
/// `e.g.`, are known without a list.
const ABBREVIATIONS: [&str; 12] = [
    "approx", "cf", "dr", "etc", "fig", "incl", "mr", "no", "nr", "resp", "st", "vs",
];

/// The most digits in an ID. A file name cannot have many more.
const MOST_DIGITS: usize = 100;

/// Knows which IDs there can be.
pub struct Labels<'t> {
    types: &'t [RecordType],
    by_prefix: HashMap<&'t str, usize>,
}

/// How a heading or an item starts.
pub enum Label<'t> {
    Entry(Start<'t>),
    /// Almost like an entry. This says why it is none, and is safe to print.
    Refused(String),
    /// With several IDs, such as a heading above the entries that they mean. This says
    /// why it is no entry itself.
    Several(String),
    /// With something like an ID, but no type has its prefix.
    Unknown(&'t str),
    /// The same, but it has too few digits too.
    Short(&'t str),
    Other,
}

/// The start of an entry.
pub struct Start<'t> {
    pub id: &'t str,
    /// The position of its type in those of the config.
    pub record_type: usize,
    /// Where the title starts, after the ID and what separates them.
    title: usize,
    /// The spans that hold both the ID and what follows it, the outer ones first.
    around: Vec<Range<usize>>,
    /// The marks at the end of each of these.
    closing: Vec<Range<usize>>,
    /// Whether marks around or before the ID say something, such as where a link leads.
    has_meaning: bool,
}

/// A title that a record can have: one line, not empty, and safe to print.
#[derive(Debug, PartialEq)]
pub struct Title {
    pub text: String,
    pub kind: TitleKind,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TitleKind {
    /// As the log has it, but for the marks around it and a full stop after it.
    Whole,
    /// Shorter, or without something that a title cannot hold, such as a link. All of
    /// it belongs in the text of the record too.
    Changed,
    /// The entry has none, so this is its ID.
    Missing,
}

impl<'t> Labels<'t> {
    pub fn new(types: &'t [RecordType]) -> Self {
        let positions = types.iter().enumerate();
        Self {
            types,
            by_prefix: positions.map(|(at, own)| (&*own.prefix, at)).collect(),
        }
    }

    /// The ID that a text starts with, and the position of its type. It must be a whole
    /// word, but a hyphen and a letter may follow, as in `ADR-012-keep.md`.
    fn id_at_start<'a>(&self, text: &'a str) -> Option<(&'a str, usize)> {
        let word = Word::at_start(text)?;
        let record_type = self.by_prefix.get(word.prefix).copied()?;
        (word.is_id() && !word.goes_on(text)).then_some((word.whole, record_type))
    }

    pub fn read(&self, text: &'t str, block: &Block) -> Label<'t> {
        let end = block.text.end;
        let mut place = block.text.start;
        // Which spans are open, by their positions in the block.
        let mut open: Vec<&Span> = Vec::new();
        let mut spans = block.spans.iter().peekable();
        // The box of a task says something too, but nobody can tell which status.
        let has_box = block.kind == BlockKind::Item
            && ["[ ] ", "[x] ", "[X] "]
                .iter()
                .any(|own| text[place..end].starts_with(own));
        if has_box {
            place += 4;
        }
        let mut has_meaning = has_box;
        loop {
            if let Some(span) = spans.next_if(|own| own.range.start <= place) {
                has_meaning |= matches!(span.kind, SpanKind::Link | SpanKind::Struck);
                place = span.inner.start;
                // A link may have no text.
                open.extend((place < span.range.end).then_some(span));
            } else if let Some(mark) = ["[", "(", "\\[", "\\("]
                .iter()
                .find(|&&mark| text[place..end].starts_with(mark))
            {
                place += mark.len();
            } else {
                break;
            }
        }
        let after = &text[place..end];
        let Some(word) = Word::at_start(after) else {
            return Label::Other;
        };
        let Some(&record_type) = self.by_prefix.get(word.prefix) else {
            return self.explain_prefix(&word, after);
        };
        if !word.is_id() || word.goes_on(after) {
            let whole: String = after
                .chars()
                .take_while(|&letter| letter.is_alphanumeric() || "-._".contains(letter))
                .collect();
            let is_only_short = word.is_short() && !word.goes_on(after);
            return Label::Refused(format!(
                "`{}` is not an ID, which is `{}-` and {FEWEST_DIGITS} or more digits{}",
                excerpt(whole.trim_end_matches(['.', '-', '_'])),
                word.prefix,
                if is_only_short {
                    format!(", such as `{}`", with_digits(word.prefix, word.number))
                } else {
                    String::new()
                }
            ));
        }

        if word.number.len() > MOST_DIGITS {
            return Label::Refused(format!(
                "{} has over {MOST_DIGITS} digits, which is too long for the name of a file",
                excerpt(word.whole)
            ));
        }
        place += word.whole.len();
        if self.names_another(&text[place..end]) {
            return Label::Several(format!(
                "it starts with {} and at least one other ID, so nobody can tell which record it \
                 would be",
                excerpt(word.whole)
            ));
        }
        let mut has_ended = place == end;
        let mut has_separator = false;
        loop {
            let rest = &text[place..end];
            if let Some(span) = open.pop_if(|own| own.inner.end <= place) {
                place = place.max(span.range.end);
                has_ended = true;
            } else if let Some(mark) = ["]", ")", "\\]", "\\)"]
                .iter()
                .find(|&&mark| !has_separator && rest.starts_with(mark))
            {
                place += mark.len();
                has_ended = true;
            } else if let Some(length) = blank_at_start(rest) {
                place += length;
                has_ended = true;
            } else if let Some(length) = separator_at_start(rest).filter(|_| !has_separator) {
                // Right after the ID, or before a space. Otherwise it is a part of the
                // title, as in `ADR-012 --force does nothing`.
                let is_apart = text[..place].ends_with(char::is_whitespace);
                let ends = rest[length..].is_empty()
                    || rest[length..].starts_with(char::is_whitespace)
                    || open
                        .last()
                        .is_some_and(|own| own.inner.end == place + length);
                if is_apart && !ends {
                    break;
                }
                place += length;
                has_separator = true;
            } else {
                break;
            }
        }
        // Such as `ADR-012's title`, or `ADR-012/13`, which only mention it.
        if !has_ended && !has_separator {
            return Label::Other;
        }
        Label::Entry(Start {
            id: word.whole,
            record_type,
            title: place,
            around: open.iter().map(|own| own.range.clone()).collect(),
            closing: open
                .iter()
                .map(|own| own.inner.end..own.range.end)
                .collect(),
            has_meaning,
        })
    }

    /// Whether a text that comes after an ID goes on with another one, as in `ADR-001,
    /// ADR-002` and `ADR-001 to ADR-050`.
    fn names_another(&self, after: &str) -> bool {
        let is_mark = |letter: char| !letter.is_alphanumeric();
        let between =
            after.trim_start_matches(|own: char| "*_`[]()\\~".contains(own) || own.is_whitespace());
        let other = between.trim_start_matches(is_mark);
        let words = ["and ", "or ", "to "];
        let word = words.iter().find_map(|word| other.strip_prefix(word));
        let other = word.map_or(other, |after| after.trim_start_matches(is_mark));
        let Some((id, _)) = self.id_at_start(other) else {
            return false;
        };
        // After these, it may be the start of the title.
        let may_be_title = between.starts_with(['.', ':', '-', '\u{2013}', '\u{2014}']);
        let has_more = other[id.len()..].contains(char::is_alphanumeric);
        other.len() < between.len() && !(may_be_title && has_more)
    }

    fn explain_prefix(&self, word: &Word<'t>, text: &str) -> Label<'t> {
        let mut own = self.types.iter().map(|own| own.prefix.as_str());
        if let Some(prefix) = own.find(|own| own.eq_ignore_ascii_case(word.prefix)) {
            return Label::Refused(format!(
                "`{}` is not an ID, because the prefix is written `{prefix}`",
                excerpt(word.whole)
            ));
        }
        let is_like_one = word.prefix.bytes().all(|byte| byte.is_ascii_uppercase());
        // Such as `CVE-2026-1234`.
        if !is_like_one || word.goes_on(text) {
            Label::Other
        } else if word.is_id() {
            Label::Unknown(word.whole)
        } else if word.is_short() {
            Label::Short(word.whole)
        } else {
            Label::Other
        }
    }
}

/// The ID that is meant by one with too few digits.
pub fn with_digits(prefix: &str, number: &str) -> String {
    format!("{prefix}-{number:0>FEWEST_DIGITS$}")
}

/// Text such as `ADR-012`, whether or not it is an ID.
struct Word<'t> {
    whole: &'t str,
    prefix: &'t str,
    number: &'t str,
}

impl<'t> Word<'t> {
    /// Letters and digits, a hyphen, and more of them of which the first is a digit.
    fn at_start(text: &'t str) -> Option<Self> {
        let is_other = |letter: char| !letter.is_alphanumeric();
        let hyphen = text.find(is_other).filter(|&end| end > 0)?;
        let number = text[hyphen..].strip_prefix('-')?;
        let number = &number[..number.find(is_other).unwrap_or(number.len())];
        number
            .starts_with(|first: char| first.is_ascii_digit())
            .then(|| Self {
                whole: &text[..hyphen + 1 + number.len()],
                prefix: &text[..hyphen],
                number,
            })
    }

    fn is_id(&self) -> bool {
        self.number.len() >= FEWEST_DIGITS && self.number.bytes().all(|byte| byte.is_ascii_digit())
    }

    /// Whether only digits are missing for an ID.
    fn is_short(&self) -> bool {
        self.number.len() < FEWEST_DIGITS && self.number.bytes().all(|byte| byte.is_ascii_digit())
    }

    /// Whether the number goes on after the word, as in `B-737-800` and `ADR-012.5`.
    fn goes_on(&self, text: &str) -> bool {
        let mut after = text[self.whole.len()..].chars();
        match after.next() {
            Some('-' | '.') => after.next().is_some_and(|next| next.is_ascii_digit()),
            Some('_') => after.next().is_some_and(char::is_alphanumeric),
            _ => false,
        }
    }
}

impl Start<'_> {
    /// Finds the title, and where in the block the text after it starts.
    pub fn title(&self, text: &str, block: &Block) -> (Title, usize) {
        let mut start = self.title;
        let mut has_meaning = self.has_meaning;
        let is_item = block.kind == BlockKind::Item;
        let mut end = block.text.end;
        let mut rest = end;
        if is_item {
            if let Some(outer) = self.around.first() {
                // Such as `**ADR-073. Title.** Text`.
                (end, rest) = (outer.end, outer.end);
            } else if let Some(span) = title_in_bold(text, block, start) {
                (end, rest) = (span.range.end, span.range.end);
            } else {
                end = end_of_sentence(text, block, start);
                rest = end;
            }
            rest = skip_separator(text, rest, block.text.end);
        }
        // What is left may have marks around it too, as in `ADR-012. **Title**`.
        if self.around.is_empty() {
            let is_around = |own: &Span| matches!(own.kind, SpanKind::Emphasis | SpanKind::Link);
            for span in block.spans.iter().filter(|own| is_around(own)) {
                if span.range == (start..end) {
                    has_meaning |= span.kind == SpanKind::Link;
                    (start, end) = (span.inner.start, span.inner.end);
                }
            }
        }
        // A title is only text, so of a link in it, only what readers see stays.
        let is_link = |own: &&Span| own.kind == SpanKind::Link && own.range.start >= start;
        let links = block.spans.iter().filter(is_link);
        let links: Vec<_> = links.take_while(|own| own.range.end <= end).collect();
        has_meaning |= !links.is_empty();
        let marks = links.iter().flat_map(|own| {
            [
                own.range.start..own.inner.start,
                own.inner.end..own.range.end,
            ]
        });
        let mut marks: Vec<_> = marks.chain(self.closing.iter().cloned()).collect();
        marks.sort_by_key(|own| own.start);
        let mut raw = String::new();
        let mut place = start;
        for marks in marks {
            raw.push_str(&text[place..marks.start.clamp(place, end)]);
            place = marks.end.clamp(place, end);
        }
        raw.push_str(&text[place..end]);
        (clean(&raw, self.id, has_meaning), rest)
    }
}

/// The bold text at a place in an item, if it is a title rather than a part of the
/// first sentence: something ends in it or after it.
fn title_in_bold<'b>(text: &str, block: &'b Block, start: usize) -> Option<&'b Span> {
    let mut spans = block.spans.iter();
    let span = spans.find(|own| own.range.start == start && own.kind == SpanKind::Emphasis)?;
    let inner = text[span.inner.clone()].trim_end();
    let after = &text[span.range.end..block.text.end];
    let line = after.trim_start_matches([' ', '\t']);
    let is_title = inner.ends_with(['.', '!', '?', ':'])
        || line.is_empty()
        || line.starts_with(['\n', '\r', '\\'])
        || separator_at_start(line).is_some();
    is_title.then_some(span)
}

/// Where the first sentence of an item ends, from this place on, or else its first
/// paragraph.
fn end_of_sentence(text: &str, block: &Block, start: usize) -> usize {
    let end = block.text.end;
    let mut spans = block.spans.iter().peekable();
    let mut place = start;
    let mut may_quote = true;
    while let Some(letter) = text[place..end].chars().next() {
        while spans.next_if(|own| own.range.start < place).is_some() {}
        // A full stop in code or in a link ends nothing.
        if let Some(span) = spans.next_if(|own| own.range.start == place) {
            place = span.range.end.max(place + letter.len_utf8()).min(end);
            continue;
        }
        // Neither does one in quotation marks, if they are closed.
        if may_quote && let '"' | '“' = letter {
            let closing = if letter == '"' { '"' } else { '”' };
            let start = place + letter.len_utf8();
            if let Some(length) = text[start..end].find(closing) {
                place = start + length + closing.len_utf8();
                continue;
            }
            may_quote = false;
        }
        place += letter.len_utf8();
        let after = &text[place..end];
        let ends = match letter {
            '。' | '！' | '？' => true,
            '.' => {
                let next = after.trim_start().chars().next();
                after.starts_with(char::is_whitespace)
                    && !next.is_some_and(char::is_lowercase)
                    && !is_abbreviation(&text[start..place - 1])
            }
            '!' | '?' => after.starts_with(char::is_whitespace),
            _ => false,
        };
        if ends {
            return place;
        }
    }
    end
}

/// Whether the last word of a text is short for something, so that a full stop after
/// it need not end a sentence.
fn is_abbreviation(text: &str) -> bool {
    let word = last_word(text);
    let is_letter = |own: &str| own.chars().count() == 1 && own.contains(char::is_alphabetic);
    word.split('.').all(is_letter) || ABBREVIATIONS.contains(&&*word.to_lowercase())
}

/// The word that a text ends with, without the marks before it, as in `(e.g`.
fn last_word(text: &str) -> &str {
    let word = text.rsplit(char::is_whitespace).next().unwrap_or_default();
    word.trim_start_matches(|own: char| !own.is_alphanumeric())
}

/// Goes past what separates a title from the text after it, which says nothing.
fn skip_separator(text: &str, start: usize, end: usize) -> usize {
    let mut place = start;
    let skip_blank = |place: usize| place + blank_at_start(&text[place..end]).unwrap_or(0);
    place = skip_blank(place);
    let rest = &text[place..end];
    if let Some(length) = separator_at_start(rest)
        && rest[length..]
            .chars()
            .next()
            .is_none_or(char::is_whitespace)
    {
        place = skip_blank(place + length);
    }
    // A line break that Markdown shows.
    let rest = &text[place..end];
    if rest.starts_with("\\\n") || rest.starts_with("\\\r") {
        place += 1;
    }
    place
}

/// The length of the spaces that a text starts with, if there are any.
fn blank_at_start(text: &str) -> Option<usize> {
    let length = text.len() - text.trim_start_matches([' ', '\t']).len();
    (length > 0).then_some(length)
}

/// The length of what separates an ID from a title, if a text starts with it.
fn separator_at_start(text: &str) -> Option<usize> {
    let first = text.chars().next()?;
    let rest = match first {
        '-' => text.trim_start_matches('-'),
        '.' | ':' | '–' | '—' | '|' | ',' | '·' => &text[first.len_utf8()..],
        _ => return None,
    };
    // An ellipsis is a part of the text.
    (!text.starts_with("..")).then_some(text.len() - rest.len())
}

/// Makes a title that a record can have.
fn clean(raw: &str, id: &str, has_meaning: bool) -> Title {
    let is_break = |letter: char| letter.is_whitespace() && is_unsafe(letter);
    let parts = raw.split(is_break).map(str::trim);
    let parts: Vec<_> = parts.filter(|part| !part.is_empty()).collect();
    let joined = parts.join(" ");
    let mut text: String = joined.chars().filter(|&own| !is_unsafe(own)).collect();
    let mut is_changed = has_meaning || text.len() != joined.len();
    let has_one_stop = text.ends_with('.') && !text.ends_with("..");
    let ends_sentence = has_one_stop && {
        let before = &text[..text.len() - 1];
        !is_abbreviation(before) || last_word(before).chars().count() == 1
    };
    if ends_sentence || text.ends_with(':') {
        text.pop();
    }
    if text.chars().count() > LONGEST_TITLE {
        is_changed = true;
        let end = text.char_indices().nth(LONGEST_TITLE - 1);
        text.truncate(end.map_or(text.len(), |(end, _)| end));
        if let Some(space) = text.rfind(' ').filter(|&space| space > text.len() / 2) {
            text.truncate(space);
        }
        text.push('…');
    }
    let text = text.trim();
    let is_written = |text| frontmatter::write(&[("title", Content::Text(text))], "").is_ok();
    if text.is_empty() || !is_written(text) {
        // Whatever cannot be written may still say something.
        let is_empty = joined.is_empty() && !is_changed;
        return Title {
            text: id.to_owned(),
            kind: if is_empty {
                TitleKind::Missing
            } else {
                TitleKind::Changed
            },
        };
    }
    Title {
        text: text.to_owned(),
        kind: if is_changed {
            TitleKind::Changed
        } else {
            TitleKind::Whole
        },
    }
}
