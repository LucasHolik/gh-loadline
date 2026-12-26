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
                let end = own.find([')', ']']);
                let end = end.filter(|end| !own[..*end].contains(['(', '[']));
                own[..end.unwrap_or(own.len())].to_owned()
            } else {
                // The next sentence is most often not about it, and would make each different.
                // After a label, it may be all that is odd, as in `Status: open. Fixed in 1.2.`
                let sentence = own.split_once(". ").map(|(own, _)| own);
                let sentence = sentence.filter(|_| value_place != Place::Label);
                let before = &line.text[if start < NEAR_START { 0 } else { start }..start];
                plain(before) + sentence.unwrap_or(&own)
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
    /// one, or right after it if this one may change what it says.
    fn status_at(&self, line: &Line, at: usize) -> Option<Range<usize>> {
        let is_changed = BEFORE.contains(&&*line.words[at].plain);
        let start = at + usize::from(is_changed);
        let length = self.status_length(&line.words[start..])?;
        Some(start..start + length)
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
        self.text[..start].contains(['(', '[', '·'])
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
            "Fixed (2026) ❌",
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
            ("Status: fixed (2026-05-05)", "fixed"),
            ("**Status: fixed (12)**", "fixed"),
            ("Status: fixed (2026) ❌", "fixed (2026) ❌"),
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
            ("Status = shipped", "Status = shipped"),
            ("Status - shipped", "Status - shipped"),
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
            // Beside the title of an item.
            ("(High, fixed)", "(High, fixed)"),
            ("[P1] [fixed]", "[P1] [fixed]"),
            ("· High · Fixed", "· High · Fixed"),
            // The same is said once.
            ("Fixed it.\nFixed it.", "Fixed it"),
            ("Not fixed yet", "Not fixed yet"),
            ("In progress. We will see.", "In progress"),
            ("2026-01-01: Fixed in part", "2026-01-01: Fixed in part"),
            ("It is still OPEN here", "It is still OPEN here"),
            ("This one was superseded", "This one was superseded"),
            ("This one was superceded", "This one was superceded"),
        ] {
            assert_eq!(words("A", text), [expected], "{text}");
        }
        // The first line may go on after the title, and later ones may be a part of a sentence.
        assert_eq!(words("A", "open for now"), ["open for now"]);
        assert_eq!(words("A", "Some are\nopen for now"), [""; 0]);
        assert_eq!(words("A", "Text.\n\nOpen for now"), ["Open for now"]);
        assert_eq!(words("A", "Text.\nfixed"), ["fixed"]);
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
            "**Decision:** Fixed the size at 8",
            "High · Fixed 2026-01-01",
            "**Decided by**: us, 2026-01-01",
            "Decided on: 2026-01-01",
            "Openings are closed-source",
            "| ID | Owner |\n| - | - |\n| 1 | Ann |",
        ] {
            assert_eq!(words("A", &format!("Text.\n{text}")), [""; 0], "{text}");
        }
    }

    /// Most say something about what the entry is for, but a status may be anywhere.
    #[test]
    fn a_title_with_a_status_anywhere_is_quoted_from_there_on() {
        for (title, expected) in [
            ("D-001. Draft: use X", "Draft: use X"),
            ("[D-001] Rejected: x", "Rejected: x"),
            ("D-001. Deprecated – x", "Deprecated – x"),
            ("A · [proposed] · 2026", "proposed"),
            ("A (Superseded by D-002)", "Superseded by D-002"),
            ("A (partly fixed)", "partly fixed"),
            ("A (status: shipped)", ""),
            ("A (Status: shipped) x", "Status: shipped"),
            ("**A** (**fixed**)", "fixed"),
            ("A. OPEN (now) — a risk", "OPEN (now) — a risk"),
            ("A is RULED, then retired by D-052", "retired by D-052"),
            ("Parser: open files leak", "open files leak"),
            ("How it was fixed", "fixed"),
            ("Use `OPEN` and [Nell]", ""),
            ("Opened (or not)", ""),
        ] {
            let found = words(title, "");
            assert_eq!(found.concat(), expected, "{title}");
        }
    }

    #[test]
    fn a_title_agrees_if_it_names_no_other_status() {
        // A status may have no letters at all.
        assert!(!said("Fixed?", "")[0].agrees_with("✅"));
        let agrees = |title: &str| said(title, "")[0].agrees_with("fixed");
        for title in [
            "Fixed: a leak",
            "A (fixed in 1.2)",
            "Fixed widths are fixed",
        ] {
            assert!(agrees(title), "{title}");
        }
        for title in [
            "Fixed, then dropped",
            "Not fixed",
            "A (fixed?)",
            "Open: fixed widths",
        ] {
            assert!(!agrees(title), "{title}");
        }
    }

    /// Whoever compares them should not have to read what agrees. After a label, only a few
    /// things do, because nobody can list all that take a status back.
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
            "Status: ✅ Fixed, 24 Dec 2026, by Ann and others",
            "Status: fixed, 1 March 2026",
            "Status: fixed (in 1.2) [#12]",
            "Status: `fixed` — 2026-01-01.",
            "| Status | `fixed` |",
            "Fixed: 2026-01-01",
            "Fixed in 1.2. It was a wrong index.",
            "Fixed – it stays “fixed”…",
            "Fixed the `open` flag",
        ] {
            assert!(agrees(text), "{text}");
        }
        for text in [
            "Status: ❌ fixed",
            "Status: fixed?",
            "Status: ~~fixed~~",
            "Status: open",
            "Status: fixed, then reopened",
            "Status: Fixed, but later overturned",
            "Status: Fixed — overturned by D-009",
            "Status: fixed 2026-01-01, on hold since March",
            "Status: `fixed` (was `open`)",
            "Status: `fixed` (was open)",
            "Fixed in 1.2, but not in 1.3",
            "Status: fixed by Ann, then dropped",
            "Status:\nfixed, then overturned",
            "| A | Status |\n| - | - |\n| x | fixed, then overturned |",
            "Status: shipped (fixed)",
            "Status: fixed. Still in 1.2.",
            "Status: not fixed",
            "The status is not fixed",
            "Partly fixed",
            "Fixed, then dropped",
            "Fixed: no",
        ] {
            assert!(!agrees(text), "{text}");
        }
    }

    /// Each stands in a line of its own, so all of them are quoted.
    #[test]
    fn every_word_for_a_status_is_known() {
        let more = [
            "Won't do",
            "On hold",
            "Canceled",
            "Superceded",
            "in-progress",
        ];
        for word in WORDS.iter().map(|(_, own)| *own).chain(more) {
            assert_eq!(words("A", &format!("Text.\n{word}")), [word]);
        }
    }
}
