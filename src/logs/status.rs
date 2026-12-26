//! Reads what a log says about the status of an entry. Only two forms can give it one: a
//! heading above it, and a line of its own such as `Status: accepted`, with nothing else
//! there. Whatever else looks like a status is only quoted, for a person to compare.

use std::collections::HashSet;
use std::ops::Range;

use crate::config::{Group, RecordType};
use crate::records::SUPERSEDED;

/// Words for a status that many logs have, whether or not a type here does.
pub const WORDS: [(Group, &str); 30] = [
    (Group::Open, "open"),
    (Group::Open, "proposed"),
    (Group::Open, "tentative"),
    (Group::Open, "draft"),
    (Group::Open, "pending"),
    (Group::Open, "investigating"),
    (Group::Open, "in progress"),
    (Group::Open, "deferred"),
    (Group::Open, "reopened"),
    (Group::Active, "accepted"),
    (Group::Active, "approved"),
    (Group::Active, "decided"),
    (Group::Active, "handled"),
    (Group::Active, "mitigated"),
    (Group::Active, "by design"),
    (Group::Retired, "superseded"),
    (Group::Retired, "replaced"),
    (Group::Retired, "deprecated"),
    (Group::Retired, "rejected"),
    (Group::Retired, "withdrawn"),
    (Group::Retired, "retired"),
    (Group::Retired, "obsolete"),
    (Group::Retired, "abandoned"),
    (Group::Retired, "cancelled"),
    (Group::Retired, "reverted"),
    (Group::Retired, "fixed"),
    (Group::Retired, "resolved"),
    (Group::Retired, "wontfix"),
    (Group::Retired, "done"),
    // It does not say how, so it is no status of a built-in type.
    (Group::Retired, "closed"),
];

/// What may come after a status in a heading, as in `## Fixed bugs`, besides the names of
/// the types. Others may make it something of its own, as in `## Open questions`.
const NOUNS: [&str; 13] = [
    "adr", "bug", "case", "decision", "defect", "entry", "finding", "issue", "item", "problem",
    "record", "task", "ticket",
];
const MONTHS: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];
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
/// What separates the parts of a line that each say something of their own.
const SEPARATORS: [&str; 8] = ["|", "·", ":", "：", "–", "—", " - ", " -- "];

/// The longest part of a text that is kept to show what an entry says, in characters.
const LONGEST_WORDS: usize = 80;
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
    /// The only status that `value` names, if nothing in it may change that.
    clear: Option<String>,
}

/// Where a word is.
#[derive(Clone, Copy)]
enum Place {
    Title,
    /// At the start of the first line of the text.
    FirstText,
    /// At the start of another line.
    Start,
    Middle,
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
        self.clear == letters(status)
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
        // Any other symbol may say something.
        let is_mark = |own: char| {
            own.is_whitespace()
                || own.is_ascii_punctuation() && !"?~".contains(own)
                || TICKS.contains(&own)
        };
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
        let mut found = self.in_title(title);
        // Whether a label stood alone, so that the next line says what it is about.
        let mut is_next = false;
        // The column of a table that has them.
        let mut column = None;
        let mut is_first = true;
        for line in lines {
            let line = start_of(line, MOST_SEARCHED);
            column = column.filter(|_| line.contains('|'));
            if !line.contains(char::is_alphanumeric) {
                continue;
            }
            let cells = || line.trim().trim_matches('|').split('|');
            if let Some(cell) = column.and_then(|own| cells().nth(own)) {
                found.push(self.quote(cell, 0, 0));
            } else if std::mem::take(&mut is_next) {
                found.push(self.quote(line, 0, 0));
            } else if let Some((start, value)) = self.find(&Line::new(line), is_first) {
                let own = self.quote(line, start, value);
                is_next = own.value.is_empty();
                found.push(own);
            } else {
                let is_label = |own: &str| plain(own).trim().eq_ignore_ascii_case(LABEL);
                column = cells().position(is_label);
            }
            is_first = false;
        }
        let mut seen = HashSet::new();
        found.retain(|own| !own.value.is_empty() && seen.insert(own.words.clone()));
        found
    }

    /// The parts of a title that look like a status.
    fn in_title(&self, title: &str) -> Vec<Said> {
        let line = Line::new(start_of(title, MOST_SEARCHED));
        let mut found = Vec::new();
        let mut after = 0;
        for at in 0..line.words.len() {
            if line.words[at].range.start < after {
                continue;
            }
            let Some((start, value)) = self.at(&line, at, Place::Title) else {
                continue;
            };
            // The colon of a label ends nothing.
            let own = &line.text[value..];
            let first = own.len() - own.trim_start_matches([' ', ':', '：']).len();
            let end = own[first..].find([')', ']', '}', '|', '·', ':', '–', '—']);
            after = end.map_or(line.text.len(), |end| value + first + end);
            found.push(self.quote(&line.text[start..after], 0, value - start));
        }
        found
    }

    /// Where the first thing in a line is that looks like a status, and where what it says
    /// starts, which may be after a label.
    fn find(&self, line: &Line, is_first: bool) -> Option<(usize, usize)> {
        // The number of an item, a date or a ticked box says nothing.
        let says_nothing =
            |own: &&Word| own.plain == "x" || own.plain.bytes().all(|own| own.is_ascii_digit());
        let start = line.words.iter().take_while(says_nothing).count();
        (start..line.words.len()).find_map(|at| {
            let place = match at == start {
                true if is_first => Place::FirstText,
                true => Place::Start,
                false => Place::Middle,
            };
            self.at(line, at, place)
        })
    }

    /// The same for what starts with one word, if anything does.
    fn at(&self, line: &Line, at: usize, place: Place) -> Option<(usize, usize)> {
        let Range { start, end } = line.words[at].range;
        let is_name = line.words[at].text.starts_with(char::is_uppercase);
        if line.words[at].plain == LABEL {
            let after = &line.text[end..];
            let mark = after.trim_start();
            let is_separator = |own: &&str| after.starts_with(*own) || mark.starts_with(*own);
            let is_label = mark.is_empty()
                || mark.starts_with(['*', '_', '`', ')', ']'])
                || SEPARATORS.iter().any(is_separator);
            let is_start = matches!(place, Place::Start | Place::FirstText);
            if is_start && is_label || is_name && mark.starts_with([':', '：']) {
                return Some((start, end));
            }
            // In a sentence, it is most often that of something else.
            let mut near = (at + 1..line.words.len()).take(NEAR_LABEL);
            let own = near.find(|&at| self.status_at(line, at).is_some())?;
            return Some((start, line.words[own].range.start));
        }
        let is_changed = BEFORE.contains(&&*line.words[at].plain);
        let status = at + usize::from(is_changed);
        let next = status + self.status_at(line, status)?;
        let is_last = next == line.words.len();
        let is_likely = match place {
            Place::Title => {
                let is_in_brackets = line.before(at).contains(['(', '[', '{']);
                is_in_brackets || (at == 0 || line.is_separated(at)) && line.ends_before(next)
            }
            // Who decided something, or when, is no status.
            _ if line.words[status].plain == "decided" && line.is_about_who(next) => false,
            Place::FirstText => true,
            // The rest of a sentence starts with a small letter.
            Place::Start => is_name || is_last,
            Place::Middle => line.is_separated(at) && line.ends_before(next),
        };
        let mut own = line.words[status..next].iter();
        let is_capital = own.all(Word::is_capital);
        // Nothing else is said of so few other things.
        let is_superseded = line.words[status].plain == SUPERSEDED;
        (is_likely || is_capital || is_superseded).then_some((start, start))
    }

    /// How many words from this one on are the name of a status, if they are not in code.
    fn status_at(&self, line: &Line, at: usize) -> Option<usize> {
        let words = &line.words[at.min(line.words.len())..];
        let mut name = String::new();
        let lengths = words
            .iter()
            .take(MOST_WORDS)
            .enumerate()
            .filter_map(|(index, own)| {
                name.push_str(&own.plain);
                (!own.is_code && self.known.contains(&name)).then_some(index + 1)
            });
        lengths.last()
    }

    /// What a line says, given where that starts, and the place after a label.
    fn quote(&self, line: &str, start: usize, value: usize) -> Said {
        let is_label = value > start;
        let is_separator = |own: char| own.is_whitespace() || "|·:：–—-=*_`)]".contains(own);
        let value = line[value..].trim_start_matches(is_separator);
        let value = value.trim_end_matches(is_separator);
        let before = plain(&line[if start < NEAR_START { 0 } else { start }..start]);
        let own = plain(&line[start..]);
        // The next sentence is most often not about it, and would make each different. After
        // a label, it may be all that is odd, as in `Status: open. Fixed in 1.2.`
        let sentence = own.split_once(". ").map(|(own, _)| own);
        let shown = before + sentence.filter(|_| !is_label).unwrap_or(&own);
        let shown = shown.trim_matches(|own: char| own.is_whitespace() || "#>|-+_.".contains(own));
        let mut words: String = shown.chars().take(LONGEST_WORDS).collect();
        if words.len() < shown.len() {
            words.push('…');
        }
        Said {
            words,
            clear: self.only_status(value),
            value: value.to_owned(),
        }
    }

    /// The status that a text starts with, if it names no other, and has nothing that may
    /// change what it says.
    fn only_status(&self, value: &str) -> Option<String> {
        let is_plain = |own: char| {
            own.is_alphanumeric()
                || own.is_whitespace()
                || own.is_ascii() && !"?~".contains(own)
                || "–—‘’“”…·".contains(own)
                || TICKS.contains(&own)
        };
        let mut line = Line::new(value);
        // Around a status, backticks are only another kind of mark.
        line.words.iter_mut().for_each(|own| own.is_code = false);
        let length = self.status_at(&line, 0)?;
        // Such as `Fixed: no`, but not `Fixed: 2026-01-02`.
        let is_question = line.after(length).trim_start().starts_with(':')
            && !line.words.get(length).is_some_and(Word::is_number);
        let name = |at: usize, length: usize| -> String {
            let words = line.words[at..at + length].iter();
            words.map(|own| own.plain.as_str()).collect()
        };
        let own = name(0, length);
        let is_other = |at: usize| {
            BEFORE.contains(&&*line.words[at].plain)
                || self
                    .status_at(&line, at)
                    .is_some_and(|length| name(at, length) != own)
        };
        let is_clear = value.chars().all(is_plain)
            && !is_question
            && !(length..line.words.len()).any(is_other);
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

    /// What is between a word and the one before it.
    fn before(&self, at: usize) -> &'t str {
        let start = at.checked_sub(1).map_or(0, |own| self.words[own].range.end);
        &self.text[start..self.words[at].range.start]
    }

    /// What is between the word before this position and the one at it, if there is one.
    fn after(&self, at: usize) -> &'t str {
        let end = self
            .words
            .get(at)
            .map_or(self.text.len(), |own| own.range.start);
        &self.text[self.words[at - 1].range.end..end]
    }

    fn is_separated(&self, at: usize) -> bool {
        SEPARATORS.iter().any(|own| self.before(at).contains(own))
    }

    /// Whether what the words before this position say ends there, or goes on with a date
    /// or with who or what did it.
    fn ends_before(&self, at: usize) -> bool {
        let is_mark = |own: char| !own.is_whitespace() && !"*_`".contains(own);
        let is_about_it = |own: &Word| own.plain == "by" || own.is_number();
        self.words.get(at).is_none_or(is_about_it) || self.after(at).contains(is_mark)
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

/// A text without the marks that only change how it looks.
fn plain(text: &str) -> String {
    text.replace(['*', '`'], "")
}

/// The start of a text, of at most so many bytes.
fn start_of(text: &str, most: usize) -> &str {
    let mut end = most.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// A text without the brackets at its end, if they hold only a number or a date.
fn without_brackets(text: &str) -> Option<&str> {
    let text = text.trim_end_matches(|own: char| !own.is_alphanumeric() && !")]".contains(own));
    let closed = text.strip_suffix([')', ']'])?;
    let open = if text.ends_with(')') { '(' } else { '[' };
    let (before, inner) = closed.rsplit_once(open)?;
    let is_number = |word: &str| {
        let is_digit = |own: char| own.is_ascii_digit();
        word.starts_with(is_digit)
            && word.ends_with(is_digit)
            && word.chars().all(|own| is_digit(own) || "-/.".contains(own))
    };
    let is_month = |word: &str| {
        let word = word.to_lowercase();
        MONTHS.iter().any(|own| *own == word || own[..3] == word)
    };
    let words = || inner.split([' ', ',']).filter(|own| !own.is_empty());
    let is_date = words().any(is_number) && words().all(|own| is_number(own) || is_month(own));
    is_date.then_some(before)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::default_types;

    fn heading(text: &str, status: &str) -> bool {
        Reader::new(&default_types()).heading(text).names(status)
    }

    #[test]
    fn a_heading_may_have_a_noun_and_a_number_after_the_status() {
        for text in [
            "Fixed",
            "FIXED",
            "**Fixed**",
            "✅ Fixed",
            "Fixed bugs",
            "Fixed Bug",
            "Fixed issues:",
            "Fixed edge cases",
            "Fixed entries",
            "Fixed (2026)",
            "Fixed [12]",
            "**Fixed (3)**:",
            "Fixed Bugs (2026-01-07)",
            "Fixed (24 December 2026)",
            "Fixed (Dec 2026)",
            // A mark at the end says as little as it always did.
            "Fixed?",
            "Fixed ()",
        ] {
            assert!(heading(text, "fixed"), "{text}");
        }
        for text in [
            "Recently fixed",
            "Resolved",
            "Not fixed",
            "Fixed costs",
            "Fixed -- Low Severity",
            "Fixed - bugs",
            "Fixed bugs issues",
            "Fixed bugs?",
            "❌ Fixed bugs",
            "❌ Fixed",
            "~~Fixed~~",
            "Fixed (in 2026)",
            "Fixed (mostly)",
            "Fixed (May)",
            "Fixed (2026) bugs",
            "Fixed (2026) (3)",
            "Fixedbugs",
            "Bugs",
            "",
        ] {
            assert!(!heading(text, "fixed"), "{text}");
        }
        assert!(heading("Won't fix", "wontfix"));
        assert!(heading("In progress", "in-progress"));
        // One that has a noun itself.
        assert!(heading("Open item", "open item"));
    }

    /// Only this can give a status, so anything else on the line is one thing too many.
    #[test]
    fn a_line_states_a_status_with_nothing_else() {
        for (line, value) in [
            ("Status: Superseded", "Superseded"),
            ("- **Status:** fixed.", "fixed."),
            ("* **Status**: ✅ Fixed\r\n", "✅ Fixed"),
            ("status : `open`", "open"),
            ("__Status:__ wont_fix", "wont_fix"),
            ("_Status_: open", "open"),
            ("Status: Tentative (a proposal)", "Tentative (a proposal)"),
        ] {
            assert_eq!(stated(line).as_deref(), Some(value), "{line}");
        }
        for line in [
            "Status:",
            "Statuses: a",
            "HTTP status: 404",
            "The status: a",
            "Status",
            "Status： open",
            "1) Status: open",
        ] {
            assert_eq!(stated(line), None, "{line}");
        }
    }

    #[test]
    fn a_status_is_the_same_with_other_marks_but_not_with_other_symbols() {
        for words in ["✅ Fixed", "✔\u{fe0f} fixed", "fixed", " FIXED ", "Fixed."] {
            assert!(is_same("fixed", words), "{words}");
        }
        for words in [
            "❓ fixed",
            "⬜ fixed",
            "☐ fixed",
            "⏳ fixed",
            "👎 fixed",
            "❌ fixed",
            "fixed ⛔",
            "¬fixed",
            "Fixed？",
            "Fixed?",
            "~~Fixed~~",
            "fixed (2026)",
            "not fixed",
            "",
            "✅",
        ] {
            assert!(!is_same("fixed", words), "{words}");
        }
        assert!(is_same("wontfix", "Won’t fix"));
        // A status may have no letters at all.
        assert!(is_same("✅", "✅") && !is_same("✅", "🐛"));
    }

    /// What an entry with this title and this text says about its status.
    fn said(title: &str, text: &str) -> Vec<Said> {
        Reader::new(&default_types()).said(title, text.lines())
    }

    fn words(title: &str, text: &str) -> Vec<String> {
        let said = said(title, text).into_iter();
        said.map(|own| own.words).collect()
    }

    /// The first line of each text, and what is quoted of it.
    #[test]
    fn whatever_looks_like_a_status_in_a_line_is_quoted() {
        for (text, expected) in [
            ("Status: shipped", "Status: shipped"),
            ("Status： open", "Status： open"),
            ("**Status** — open", "Status — open"),
            ("**Status** shipped", "Status shipped"),
            ("Status = open", "Status = open"),
            ("1) Status: open", "1) Status: open"),
            ("- [x] Status: open", "[x] Status: open"),
            ("> **Status:** open", "Status: open"),
            ("Decision status: open", "Decision status: open"),
            (
                "**Date:** 2026-01-01 **Status:** x",
                "Date: 2026-01-01 Status: x",
            ),
            ("Its status is now open", "Its status is now open"),
            ("Status: open. Fixed in 1.2", "Status: open. Fixed in 1.2"),
            ("Status: ❓\n\nText", "Status: ❓"),
            // A label and what it is about need not be on one line.
            ("#### Status\n\nShipped", "Shipped"),
            ("**Status:**\n- Shipped", "Shipped"),
            // In a table.
            ("| **Status:** | shipped |", "Status: | shipped"),
            ("| Status: open | x |", "Status: open | x"),
            ("| Date | Status |\n| - | - |\n| x | Shipped |", "Shipped"),
            (
                "| A | Status |\n| - | - |\n| 1 | |\n\n| A | B |\n| - | - |\n| x | y |\n| x | Open |",
                "x | Open",
            ),
            ("| Date | Now |\n| - | - |\n| x | Open |", "x | Open"),
            // Without a label.
            ("**SUPERSEDED** by D-002", "SUPERSEDED by D-002"),
            ("Superseded by: D-027", "Superseded by: D-027"),
            ("wontfix: no", "wontfix: no"),
            ("open", "open"),
            ("- [x] Fixed it", "[x] Fixed it"),
            // The same is said once.
            ("Fixed it.\nFixed it.", "Fixed it"),
            ("Not fixed yet", "Not fixed yet"),
            ("In progress. We will see.", "In progress"),
            ("2026-01-01: Fixed in part", "2026-01-01: Fixed in part"),
            ("**Decision:** Rejected", "Decision: Rejected"),
            ("High · Fixed 2026-01-01", "High · Fixed 2026-01-01"),
            ("It is still OPEN here", "It is still OPEN here"),
            ("This one was superseded", "This one was superseded"),
        ] {
            assert_eq!(words("A", text), [expected], "{text}");
        }
        // The first line may go on after the title, and later ones may be a part of a sentence.
        assert_eq!(words("A", "open for now"), ["open for now"]);
        assert_eq!(words("A", "Some are\nopen for now"), [""; 0]);
        assert_eq!(words("A", "Text.\n\nOpen for now"), ["Open for now"]);
        assert_eq!(words("A", "Text.\nfixed"), ["fixed"]);
        for own in ["|", "·", ": ", "：", "–", "—", " - ", " -- "] {
            let text = format!("Text{own}Fixed");
            assert_eq!(words("A", &text), [text]);
        }
        for own in [
            "Not",
            "Never",
            "Now",
            "Still",
            "Partially",
            "Partly",
            "Mostly",
            "Already",
        ] {
            let text = format!("{own} fixed in 1.2");
            assert_eq!(words("A", &format!("Text.\n{text}")), [text]);
        }
        let long = format!("{} and Status: open", "word ".repeat(20));
        assert_eq!(words("A", &long), ["Status: open"]);
        let long = format!("Status: {}", "word ".repeat(20));
        let [own] = &words("A", &long)[..] else {
            panic!("nothing is quoted");
        };
        assert_eq!(own.chars().count(), LONGEST_WORDS + 1);
        assert!(own.ends_with('…'));
    }

    /// Logs of software are full of these.
    #[test]
    fn a_status_of_something_else_is_not_quoted() {
        for text in [
            "The exit status is 2.",
            "The HTTP status: 404",
            "It returns status 500, and the page stays empty.",
            "The `status` field holds `open`.",
            "A status page.",
            "Status quo is fine.",
            "The status of what the parser reads is most often open.",
            "Note: Open files leak",
            "We leave the files open.",
            "Two states: open and closed.",
            "It was rejected by the server.",
            "`Closed += handler` in the constructor.",
            "**Decided by**: us, 2026-01-01",
            "Decided on: 2026-01-01",
            "Openings are closed-source",
            "| ID | Owner |\n| - | - |\n| 1 | Ann |",
        ] {
            assert_eq!(words("A", &format!("Text.\n{text}")), [""; 0], "{text}");
        }
    }

    #[test]
    fn whatever_stands_beside_a_title_and_looks_like_a_status_is_quoted() {
        for (title, expected) in [
            ("A · [proposed] · 2026", &["proposed"][..]),
            ("A (Superseded by D-002)", &["Superseded by D-002"]),
            ("A (partly fixed)", &["partly fixed"]),
            ("A (status: shipped)", &[]),
            ("A (Status: shipped) x", &["Status: shipped"]),
            ("A. OPEN — central risk", &["OPEN"]),
            ("A — superseded", &["superseded"]),
            ("A - Fixed 2026-01-01", &["Fixed 2026-01-01"]),
            ("Draft: A", &["Draft"]),
            ("[open] A [closed]", &["open", "closed"]),
            ("A (Status: fixed)", &["Status: fixed"]),
            ("WON'T FIX: a", &["WON'T FIX"]),
            ("**A** (**fixed**)", &["fixed"]),
            // These are about something else, or in code.
            ("Open files stay in memory", &[]),
            ("Parser: open files leak", &[]),
            ("Use `OPEN` and [Nell]", &[]),
            ("Opened (or not)", &[]),
            ("How it was fixed", &[]),
        ] {
            assert_eq!(words(title, ""), expected, "{title}");
        }
    }

    /// Whoever compares them should not have to read what agrees.
    #[test]
    fn what_says_the_same_and_nothing_else_agrees() {
        let agrees = |text: &str| {
            let said = said("A", text);
            assert_eq!(said.len(), 1, "{text}");
            said[0].agrees_with("fixed")
        };
        for text in [
            "Status: Fixed",
            "**Status:** fixed (2026-01-01)",
            "Status: ✅ Fixed in 1.2, by Ann",
            "Fixed: 2026-01-01",
            "| Status | `fixed` |",
            "Fixed in 1.2. It was a wrong index.",
            "Status: fixed – it stays “fixed”…",
        ] {
            assert!(agrees(text), "{text}");
        }
        for text in [
            "Status: ❌ fixed",
            "Status: fixed?",
            "Status: ~~fixed~~",
            "Status: open",
            "Status: fixed, then reopened",
            "Status: shipped (fixed)",
            "Status: fixed. Still in 1.2.",
            "Status: not fixed",
            "Partly fixed",
            "Fixed: no",
        ] {
            assert!(!agrees(text), "{text}");
        }
    }
}
