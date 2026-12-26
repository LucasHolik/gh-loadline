//! Reads what a log says about the status of an entry. Only two forms can give it one: a
//! heading above it, and a line of its own such as `Status: accepted`, with nothing else
//! there. Whatever else looks like a status is only quoted, for a person to compare.

use std::collections::HashSet;
use std::ops::Range;

use crate::config::{Group, RecordType};
use crate::records::SUPERSEDED;

/// Words for a status that many logs have, whether or not a type here does. `invalid` and
/// `duplicate` are not here, because most titles with them are about data.
pub const WORDS: [(Group, &str); 37] = [
    (Group::Open, "open"),
    (Group::Open, "proposed"),
    (Group::Open, "tentative"),
    (Group::Open, "draft"),
    (Group::Open, "pending"),
    (Group::Open, "investigating"),
    (Group::Open, "in progress"),
    (Group::Open, "deferred"),
    (Group::Open, "postponed"),
    (Group::Open, "on hold"),
    (Group::Open, "reopened"),
    (Group::Active, "accepted"),
    (Group::Active, "approved"),
    (Group::Active, "decided"),
    (Group::Active, "handled"),
    (Group::Active, "mitigated"),
    (Group::Active, "by design"),
    (Group::Retired, "superseded"),
    (Group::Retired, MISSPELT),
    (Group::Retired, "replaced"),
    (Group::Retired, "deprecated"),
    (Group::Retired, "rejected"),
    (Group::Retired, "declined"),
    (Group::Retired, "withdrawn"),
    (Group::Retired, "retired"),
    (Group::Retired, "obsolete"),
    (Group::Retired, "abandoned"),
    (Group::Retired, "dropped"),
    (Group::Retired, "cancelled"),
    (Group::Retired, "canceled"),
    (Group::Retired, "reverted"),
    (Group::Retired, "fixed"),
    (Group::Retired, "resolved"),
    (Group::Retired, "wontfix"),
    (Group::Retired, "wont do"),
    (Group::Retired, "done"),
    // It does not say how, so it is no status of a built-in type.
    (Group::Retired, "closed"),
];
/// How many people write `superseded`.
const MISSPELT: &str = "superceded";

/// What may come after a status in a heading, as in `## Fixed bugs`, besides the names of
/// the types. Others may make it something of its own, as in `## Open questions`.
const NOUNS: [&str; 13] = [
    "adr", "bug", "case", "decision", "defect", "entry", "finding", "issue", "item", "problem",
    "record", "task", "ticket",
];
const MONTHS: &str = "january february march april may june july august september october \
                      november december";
/// Symbols that say no more than the word next to them. Any other may turn it into its
/// opposite. The last one only changes how the one before it looks.
const TICKS: [char; 3] = ['✅', '✔', '\u{fe0f}'];
/// Words that change what one after them says, as in `Not fixed`.
const BEFORE: [&str; 8] = [
    "not",
    "never",
    "now",
    "still",
    "partially",
    "partly",
    "mostly",
    "already",
];
/// The word that comes before what a line says.
const LABEL: &str = "status";
/// What comes after that word if it is a label at the start of a line.
const AFTER_LABEL: &str = ":：|·–—-=*_`)]";

/// The longest part of a text that is kept to show what an entry says, in characters.
const LONGEST_WORDS: usize = 80;
/// How much of a sentence is read from its "Not" on, in bytes. More than is shown.
const LONGEST_DENIAL: usize = 200;
/// How much of a line is searched, in bytes.
const MOST_SEARCHED: usize = 2_000;
/// How far into a line something may be to be shown with all that comes before it.
const NEAR_START: usize = 40;
/// The most words that the name of a status has.
const MOST_WORDS: usize = 3;
/// How many words after `status` in a sentence are searched for one that says which.
const NEAR_LABEL: usize = 5;

/// Knows the words for a status, those of the types included.
pub struct Reader {
    known: HashSet<String>,
    /// The nouns that a heading may have after a status.
    nouns: Vec<String>,
}

/// A heading, as far as it may be the name of a status.
pub struct Heading {
    /// All of it, and what is left without a noun.
    names: Vec<Name>,
    /// Whether brackets after that say something else, such as a year.
    pub has_brackets: bool,
}

/// Words that may be the name of a status. They are read once, because they may be long, and
/// are compared with many.
struct Name {
    /// In lower case.
    words: String,
    letters: Option<String>,
}

/// Something in an entry that looks like its status.
#[derive(Debug)]
pub struct Said {
    /// The first words of it, as they are in the log.
    pub words: String,
    /// All that comes from the status on.
    value: String,
    /// The status that it names, if nothing in it may change that.
    clear: Option<String>,
}

/// Which text of an entry something is in, or that it comes after a label there.
#[derive(Clone, Copy, PartialEq)]
enum Place {
    Title,
    FirstLine,
    Line,
    Label,
}

/// A line, or the title of an entry, with its words.
struct Line<'t> {
    text: &'t str,
    words: Vec<Word<'t>>,
}

struct Word<'t> {
    range: Range<usize>,
    text: &'t str,
    /// Its letters and digits, in lower case.
    plain: String,
    is_code: bool,
}

/// Whether some words are only the name of this status, however it is written: `Won't fix`
/// is `wontfix`, and `✅ Fixed` is `fixed`. With a question mark or anything else that may
/// change what it says, they are not.
pub fn is_same(status: &str, words: &str) -> bool {
    Name::new(words).is(status)
}

/// The letters and digits of a text in lower case, if what is between them says nothing.
fn letters(text: &str) -> Option<String> {
    let mut found = String::new();
    for letter in text.chars() {
        if letter.is_alphanumeric() {
            found.extend(letter.to_lowercase());
        } else if !(letter.is_whitespace() || "-_'’*`".contains(letter) || TICKS.contains(&letter))
        {
            return None;
        }
    }
    (!found.is_empty()).then_some(found)
}

/// What a line such as `- **Status**: accepted` says, if there is nothing else on it.
pub fn stated(line: &str) -> Option<String> {
    // Most lines have none, and the rest takes time.
    if !line.contains(':') {
        return None;
    }
    let line = plain(line);
    let line = line.trim();
    let line = line.strip_prefix(['-', '+']).unwrap_or(line);
    let is_mark = |own: char| own == '_' || own.is_whitespace();
    let (label, value) = line.trim_matches(is_mark).split_once(':')?;
    let value = value.trim_matches(is_mark);
    let is_status = label.trim_matches(is_mark).eq_ignore_ascii_case(LABEL);
    // A number or a date in brackets says no more than it does in a heading.
    let value = without_brackets(value).unwrap_or(value).trim_end();
    (is_status && !value.is_empty()).then(|| value.to_owned())
}

impl Name {
    fn new(words: &str) -> Self {
        let words = words.trim();
        let words = words.strip_suffix('.').unwrap_or(words);
        Self {
            words: words.to_lowercase(),
            letters: letters(words),
        }
    }

    fn is(&self, status: &str) -> bool {
        self.words == status.to_lowercase()
            || self.letters.is_some() && self.letters == letters(status)
    }
}

impl Heading {
    /// Whether it is the name of this status, and nothing else that matters.
    pub fn names(&self, status: &str) -> bool {
        self.names.iter().any(|own| own.is(status))
    }
}

impl Said {
    /// Whether it says that the status is this one, and nothing that may change that.
    pub fn agrees_with(&self, status: &str) -> bool {
        self.clear.is_some() && self.clear == letters(status)
    }

    /// The part of the words that denies a status, if any does, as `denied` has it.
    pub fn denial(&self) -> Option<&str> {
        let mut starts = ["Not ", "NOT "]
            .into_iter()
            .filter_map(|own| self.words.find(own));
        let start = starts.next()?;
        Some(before_bracket(first_sentence(&self.words[start..])))
    }

    /// Whether it is only the name of this status.
    pub fn is_only(&self, status: &str) -> bool {
        is_same(status, &self.value)
    }
}

impl Reader {
    pub fn new(types: &[RecordType]) -> Self {
        let statuses = types.iter().flat_map(|own| &own.statuses);
        let statuses = statuses.map(|(_, own)| own.as_str());
        let words = WORDS.iter().map(|(_, own)| *own);
        let names = types.iter().map(|own| own.name.to_lowercase());
        let names = names.map(|own| own.replace(['-', '_'], " "));
        let all: Vec<_> = names.chain(NOUNS.map(str::to_owned)).collect();
        let plural = |own: &String| match own.strip_suffix('y') {
            Some(start) => format!("{start}ies"),
            None => format!("{own}s"),
        };
        Self {
            known: words.chain(statuses).filter_map(letters).collect(),
            nouns: all.iter().map(plural).chain(all.iter().cloned()).collect(),
        }
    }

    /// Reads the text of a heading.
    pub fn heading(&self, text: &str) -> Heading {
        // After one word alone, a question mark says as little as it always did.
        let whole = text.trim_matches(|own| own == '?' || is_mark(own));
        let without = without_brackets(text);
        let core = without.unwrap_or(text).trim_matches(is_mark).to_lowercase();
        let before_noun = self.nouns.iter().find_map(|noun| {
            let before = core.strip_suffix(noun.as_str())?;
            let own = before.trim_end();
            (own.len() < before.len() && own.ends_with(char::is_alphanumeric))
                .then(|| own.to_owned())
        });
        let names = [whole, &core].into_iter().chain(before_noun.as_deref());
        Heading {
            names: names.map(Name::new).collect(),
            has_brackets: without.is_some(),
        }
    }

    /// Whatever looks like a status in the title of an entry, and in the lines after that.
    /// Some of it is about something else, because one that nobody notices is worse.
    pub fn said<'t>(&self, title: &str, lines: impl Iterator<Item = &'t str>) -> Vec<Said> {
        let title = start_of(title, MOST_SEARCHED);
        let own = self.find(&Line::new(title), Place::Title);
        let mut found: Vec<_> = own.into_iter().collect();
        // Whether a label stood alone, so that the next line says what it is about.
        let mut is_next = false;
        // The column of a table that has them.
        let mut column = None;
        let mut place = Place::FirstLine;
        for line in lines {
            let line = start_of(line, MOST_SEARCHED);
            column = column.filter(|_| line.contains('|'));
            if !line.contains(char::is_alphanumeric) {
                continue;
            }
            let cells = || line.trim().trim_matches('|').split('|');
            if let Some(cell) = column.and_then(|own| cells().nth(own)) {
                found.push(self.quote(cell, cell, Place::Label));
            } else if std::mem::take(&mut is_next) {
                found.push(self.quote(line, line, Place::Label));
            } else if let Some(own) = self.find(&Line::new(line), place) {
                is_next = own.value.is_empty();
                found.push(own);
            } else {
                let is_label = |own: &str| plain(own).trim().eq_ignore_ascii_case(LABEL);
                column = cells().position(is_label);
            }
            place = Place::Line;
        }
        let mut seen = HashSet::new();
        found.retain(|own| !own.value.is_empty() && seen.insert(own.words.clone()));
        found
    }

    /// Whatever in a text denies a status, as `Not handled, low priority` does, wherever that
    /// is in a line. A "Not" with a capital starts a sentence, and few say that of anything
    /// else. One counts only if it is at a place that is meant, given in bytes.
    pub fn denied(&self, text: &str, is_meant: impl Fn(usize) -> bool) -> Vec<Said> {
        let starts = text.match_indices('N').map(|(at, _)| at).filter(|&at| {
            let is_whole = !text[..at].ends_with(char::is_alphanumeric);
            is_whole && ["Not", "NOT"].contains(&start_of(&text[at..], 3)) && is_meant(at)
        });
        let mut seen = HashSet::new();
        let found = starts.filter_map(|at| self.denial(start_of(&text[at..], LONGEST_DENIAL)));
        let found = found.filter(|own| seen.insert(own.clone()));
        let quoted = found.map(|own| self.quote(&own, &own, Place::Line));
        quoted.collect()
    }

    /// The sentence that a text starts with, if "Not" or "Not yet" and a status start it.
    fn denial(&self, text: &str) -> Option<String> {
        let line = Line::new(text);
        let status = self.status_at(&line, 0)?;
        let [not, next, ..] = &line.words[..] else {
            return None;
        };
        // They may be on two lines, but not in two sentences or paragraphs.
        let is_gap = |own: char| own.is_whitespace() || "*_>".contains(own);
        let is_together = |pair: &[Word]| {
            let between = &text[pair[0].range.end..pair[1].range.start];
            between.chars().all(is_gap) && between.matches('\n').count() < 2
        };
        let mut pairs = line.words[..=status.start.max(1)].windows(2);
        if not.plain != "not" || !pairs.all(is_together) {
            return None;
        }
        let end = line.words[status.end - 1].range.end;
        let line_end = text[end..].find(['\n', '\r']);
        let end = line_end.map_or(text.len(), |own| end + own);
        let own = format!("{} {}", not.text, plain(&text[next.range.start..end]));
        let own = own.split_whitespace().collect::<Vec<_>>().join(" ");
        let own = before_bracket(first_sentence(&own));
        // The last one in a text may have no other after it.
        Some(own.trim_end_matches('.').to_owned())
    }

    /// The first thing in a line that looks like a status, with all that comes after it.
    fn find(&self, line: &Line, place: Place) -> Option<Said> {
        // The number of an item, a date or a ticked box says nothing.
        let says_nothing = |own: &&Word| own.plain == "x" || own.is_number();
        let first = line.words.iter().take_while(says_nothing).count();
        (first..line.words.len()).find_map(|at| {
            let (value, value_place) = self.at(line, at, at == first, place)?;
            let start = line.words[at].range.start;
            let own = plain(&line.text[start..]);
            let shown = if place == Place::Title {
                // It often stands in brackets of its own.
                before_bracket(&own).to_owned()
            } else {
                // The next sentence is most often not about it, and would make each different.
                // After a label, it may be all that is odd, as in `Status: open. Fixed in 1.2.`
                let is_label = value_place == Place::Label;
                let own = if is_label { &own } else { first_sentence(&own) };
                let before = &line.text[if start < NEAR_START { 0 } else { start }..start];
                plain(before) + own
            };
            Some(self.quote(&shown, &line.text[value..], value_place))
        })
    }

    /// Where what a line says about a status starts, if it does so with this word.
    fn at(&self, line: &Line, at: usize, is_first: bool, place: Place) -> Option<(usize, Place)> {
        let word = &line.words[at];
        let is_name = word.text.starts_with(char::is_uppercase);
        if word.plain == LABEL {
            let mark = line.text[word.range.end..].trim_start();
            let is_label = mark.is_empty() || mark.starts_with(|own| AFTER_LABEL.contains(own));
            if is_first && is_label || is_name && mark.starts_with([':', '：']) {
                return Some((word.range.end, Place::Label));
            }
            // In a sentence, it is most often that of something else.
            let mut near = (at + 1..line.words.len()).take(NEAR_LABEL);
            let own = near.find(|&at| self.status_at(line, at).is_some())?;
            return Some((line.words[own].range.start, place));
        }
        let status = self.status_at(line, at)?;
        let own = &line.words[status.clone()];
        let is_likely = match place {
            Place::Title => true,
            // Who decided something, or when, is no status.
            _ if own[0].plain == "decided" && line.is_about_who(status.end) => false,
            // Beside the title of an item, others may come before it, as in `(High, fixed)`.
            Place::FirstLine if is_first || line.starts_with_mark() => true,
            // The rest of a sentence starts with a small letter.
            _ => is_first && (is_name || status.end == line.words.len()),
        };
        // Nothing else is said of so few other things.
        let is_superseded = [SUPERSEDED, MISSPELT].contains(&&*own[0].plain);
        (is_likely || is_superseded || own.iter().all(Word::is_capital))
            .then_some((word.range.start, place))
    }

    /// The words that are the name of a status, if they are not in code and it starts at this
    /// one, or right after it if this one may change what it says, as "not yet" does too. A
    /// type may have a status that starts with such a word itself.
    fn status_at(&self, line: &Line, at: usize) -> Option<Range<usize>> {
        let from = |start: usize| {
            let length = self.status_length(&line.words[start..])?;
            Some(start..start + length)
        };
        let is_word = |at: usize, own: &str| line.words.get(at).is_some_and(|it| it.plain == own);
        let before = if is_word(at, "not") && is_word(at + 1, "yet") {
            2
        } else {
            usize::from(BEFORE.contains(&&*line.words[at].plain))
        };
        from(at).or_else(|| (before > 0).then(|| from(at + before))?)
    }

    /// How many of these words, from the first one on, are the name of a status.
    fn status_length(&self, words: &[Word]) -> Option<usize> {
        let mut name = String::new();
        let lengths = words.iter().take(MOST_WORDS).enumerate();
        let lengths = lengths.filter_map(|(index, own)| {
            name.push_str(&own.plain);
            (!own.is_code && self.known.contains(&name)).then_some(index + 1)
        });
        lengths.last()
    }

    /// What is shown of a text, and what it says about a status.
    fn quote(&self, shown: &str, value: &str, place: Place) -> Said {
        let shown = plain(shown);
        let shown = shown.trim_matches(|own: char| own.is_whitespace() || "#>|-+_.".contains(own));
        let mut words: String = shown.chars().take(LONGEST_WORDS).collect();
        if words.len() < shown.len() {
            words.push('…');
        }
        let is_mark = |own: char| own.is_whitespace() || AFTER_LABEL.contains(own);
        // After a label, backticks are only another kind of mark.
        let value = match place {
            Place::Label => plain(value),
            _ => value.to_owned(),
        };
        let value = value.trim_matches(is_mark);
        Said {
            words,
            clear: self.only_status(value, place),
            value: value.to_owned(),
        }
    }

    /// The status that a text starts with, if it names no other, and has nothing that may
    /// change what it says.
    fn only_status(&self, value: &str, place: Place) -> Option<String> {
        let is_plain = |own: char| {
            own.is_alphanumeric()
                || own.is_whitespace()
                || own.is_ascii() && !"?~".contains(own)
                || "–—‘’“”…·".contains(own)
                || TICKS.contains(&own)
        };
        let line = Line::new(value);
        let name = |words: &[Word]| -> String { words.iter().map(|own| &*own.plain).collect() };
        let length = self.status_length(&line.words)?;
        let own = name(&line.words[..length]);
        let is_other = |at: usize| {
            let words = &line.words[at..];
            BEFORE.contains(&&*words[0].plain)
                || self
                    .status_length(words)
                    .is_some_and(|length| name(&words[..length]) != own)
        };
        let rest = &value[line.words[length - 1].range.end..];
        let is_more = match place {
            Place::Title => false,
            Place::Label => !only_adds(rest),
            // Such as `Fixed: no`, but not `Fixed: 2026-01-02`.
            _ => {
                rest.trim_start().starts_with(':')
                    && !line.words.get(length).is_some_and(Word::is_number)
            }
        };
        let is_clear =
            value.chars().all(is_plain) && !is_more && !(length..line.words.len()).any(is_other);
        is_clear.then_some(own)
    }
}

impl<'t> Line<'t> {
    fn new(text: &'t str) -> Self {
        let mut words = Vec::new();
        let mut is_code = false;
        let mut place = 0;
        while let Some(letter) = text[place..].chars().next() {
            is_code ^= letter == '`';
            if !letter.is_alphanumeric() {
                place += letter.len_utf8();
                continue;
            }
            let is_part = |own: char| own.is_alphanumeric() || "-_'’".contains(own);
            let whole = &text[place..];
            let whole = &whole[..whole.find(|own| !is_part(own)).unwrap_or(whole.len())];
            let own = whole.trim_end_matches(|own: char| !own.is_alphanumeric());
            let letters = own.chars().filter(|own| own.is_alphanumeric());
            words.push(Word {
                range: place..place + own.len(),
                text: own,
                plain: letters.flat_map(char::to_lowercase).collect(),
                is_code,
            });
            place += whole.len();
        }
        Self { text, words }
    }

    fn starts_with_mark(&self) -> bool {
        let start = self.words.first().map_or(0, |own| own.range.start);
        self.text[..start].contains(['(', '['])
    }

    fn is_about_who(&self, at: usize) -> bool {
        let next = self.words.get(at);
        next.is_some_and(|own| ["by", "on"].contains(&&*own.plain))
    }
}

impl Word<'_> {
    fn is_capital(&self) -> bool {
        self.text.len() > 1 && !self.text.contains(char::is_lowercase)
    }

    /// Whether it is a number or starts with one, as a date does.
    fn is_number(&self) -> bool {
        self.plain.starts_with(|own: char| own.is_ascii_digit())
    }
}

/// Whether a symbol around a status says nothing. Any other may.
fn is_mark(own: char) -> bool {
    own.is_whitespace() || own.is_ascii_punctuation() && !"?~".contains(own) || TICKS.contains(&own)
}

/// A text without the marks that only change how it looks.
fn plain(text: &str) -> String {
    text.replace(['*', '`'], "")
}

fn first_sentence(text: &str) -> &str {
    text.split_once(". ").map_or(text, |(own, _)| own)
}

/// A text up to a bracket that closes there, but was opened before it.
fn before_bracket(text: &str) -> &str {
    let end = text.find([')', ']']);
    let end = end.filter(|end| !text[..*end].contains(['(', '[']));
    &text[..end.unwrap_or(text.len())]
}

/// The start of a text, of at most so many bytes.
fn start_of(text: &str, most: usize) -> &str {
    let mut end = most.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// Whether what comes after a status only says when, which or who: a number, a date, anything
/// in brackets, or `by` and whatever follows.
fn only_adds(rest: &str) -> bool {
    let mut depth = 0_usize;
    let is_outside = |own: &char| {
        depth += usize::from("([".contains(*own));
        let is_outside = depth == 0;
        depth = depth.saturating_sub(usize::from(")]".contains(*own)));
        is_outside
    };
    let outside: String = rest.chars().filter(is_outside).collect();
    let words = Line::new(&outside).words;
    let mut words = words.iter().take_while(|own| own.plain != "by");
    words.all(|own| own.is_number() || is_month(own.text))
}

fn is_month(word: &str) -> bool {
    let word = word.to_lowercase();
    MONTHS.split(' ').any(|own| own == word || own[..3] == word)
}

/// A text without the brackets at its end, if they hold only a number or a date.
fn without_brackets(text: &str) -> Option<&str> {
    let text = text.trim_end_matches(|own| is_mark(own) && !")]".contains(own));
    let closed = text.strip_suffix([')', ']'])?;
    let open = if text.ends_with(')') { '(' } else { '[' };
    let (before, inner) = closed.rsplit_once(open)?;
    let is_number = |word: &str| {
        let is_digit = |own: char| own.is_ascii_digit();
        word.starts_with(is_digit)
            && word.ends_with(is_digit)
            && word.chars().all(|own| is_digit(own) || "-/.".contains(own))
    };
    let words = || inner.split([' ', ',']).filter(|own| !own.is_empty());
    let is_date = words().any(is_number) && words().all(|own| is_number(own) || is_month(own));
    is_date.then_some(before)
}

#[cfg(test)]
mod tests;
