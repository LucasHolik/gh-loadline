//! Reads what a log says about the status of an entry: in a heading above it, on a line
//! of its own such as `Status: accepted`, and in its title. Only the first two can give it
//! one, and only if nothing else is there. The rest is for a person to compare.

use crate::config::{Group, RecordType};

/// Words for a status that many logs have, whether or not a type here does.
pub const WORDS: [(Group, &str); 29] = [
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
/// Symbols that may turn the word next to them into its opposite.
const CROSSES: [char; 8] = ['❌', '❎', '✗', '✘', '✖', '✕', '🚫', '⛔'];

/// The longest part of a text that is kept to show what an entry says.
const LONGEST_WORDS: usize = 80;
/// How much of a title is searched, in characters.
const LONGEST_TITLE: usize = 2_000;

/// A heading, as far as it may be the name of a status.
pub struct Heading {
    /// All of it, and what is left without a noun, both in lower case.
    names: Vec<String>,
    /// Whether brackets after that say something else, such as a year.
    pub has_brackets: bool,
}

/// Something that an entry says about its own status, which did not give it one.
#[derive(Debug, PartialEq)]
pub struct Said {
    /// The first words of it, as they are in the log.
    pub words: String,
    pub is_title: bool,
}

/// The nouns that a heading may have after a status, given the types.
pub fn nouns(types: &[RecordType]) -> Vec<String> {
    let names = types.iter().map(|own| own.name.to_lowercase());
    let names = names.map(|own| own.replace(['-', '_'], " "));
    let all: Vec<_> = names.chain(NOUNS.map(str::to_owned)).collect();
    let plural = |own: &String| match own.strip_suffix('y') {
        Some(start) => format!("{start}ies"),
        None => format!("{own}s"),
    };
    all.iter().map(plural).chain(all.iter().cloned()).collect()
}

/// Whether some words are only the name of this status, however it is written: `Won't fix`
/// is `wontfix`, and `✅ Fixed` is `fixed`. With a question mark or anything else that may
/// change what it says, they are not.
pub fn is_same(status: &str, words: &str) -> bool {
    let words = words.trim();
    let words = words.strip_suffix('.').unwrap_or(words);
    words.to_lowercase() == status.to_lowercase()
        || letters(words).is_some_and(|own| letters(status).is_some_and(|status| own == status))
}

/// The letters and digits of a text in lower case, if what is between them says nothing.
fn letters(text: &str) -> Option<String> {
    let mut found = String::new();
    for letter in text.chars() {
        if letter.is_alphanumeric() {
            found.extend(letter.to_lowercase());
        } else if letter.is_ascii() || CROSSES.contains(&letter) {
            let is_plain = letter.is_whitespace() || "-_'*`".contains(letter);
            if !is_plain {
                return None;
            }
        }
    }
    (!found.is_empty()).then_some(found)
}

impl Heading {
    /// Reads the text of a heading, given the nouns that may be in it.
    pub fn new(text: &str, nouns: &[String]) -> Self {
        let is_mark = |own: char| !own.is_alphanumeric();
        let whole = text.trim_matches(is_mark).to_lowercase();
        let without = without_brackets(text);
        let core = without.unwrap_or(text).trim_matches(is_mark).to_lowercase();
        let before_noun = nouns.iter().find_map(|noun| {
            let before = core.strip_suffix(noun.as_str())?;
            let own = before.trim_end();
            (own.len() < before.len() && own.ends_with(char::is_alphanumeric))
                .then(|| own.to_owned())
        });
        Self {
            names: [whole, core].into_iter().chain(before_noun).collect(),
            has_brackets: without.is_some(),
        }
    }

    /// Whether it is the name of this status, and nothing else that matters.
    pub fn names(&self, status: &str) -> bool {
        self.names.iter().any(|own| is_same(status, own))
    }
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

/// What a line such as `- **Status**: accepted` says, if there is nothing else on it.
pub fn in_line(line: &str) -> Option<String> {
    let line = plain(line);
    let line = line.trim();
    let line = line.strip_prefix(['-', '+']).unwrap_or(line);
    let (label, value) = line.trim().trim_matches('_').split_once(':')?;
    let label = label.trim_matches('_');
    let value = value.trim_matches(|own: char| own == '_' || own.is_whitespace());
    let value = value.strip_suffix('.').unwrap_or(value);
    let is_status = label.trim().eq_ignore_ascii_case("status") && !value.is_empty();
    is_status.then(|| start_of(value))
}

/// What the lines of an entry say about a status in any way: also in a table, after
/// something else on a line, or below a heading `Status`.
pub fn mentioned<'t>(lines: impl Iterator<Item = &'t str>) -> Vec<String> {
    let mut found = Vec::new();
    let mut is_next = false;
    for line in lines {
        let is_blank = line.trim().is_empty();
        if !is_next && !has_label(line) || is_blank {
            continue;
        }
        let line = plain(line);
        if is_next {
            is_next = false;
            if !has_label(&line) {
                found.push(start_of(line.trim()));
                continue;
            }
        }
        match value_in(&line) {
            Some("") => is_next = true,
            Some(value) => found.push(start_of(value)),
            None => {}
        }
    }
    found
}

/// The word that comes before what a line says.
const LABEL: &str = "status";

fn has_label(line: &str) -> bool {
    let mut words = line.as_bytes().windows(LABEL.len());
    words.any(|own| own.eq_ignore_ascii_case(LABEL.as_bytes()))
}

/// What comes after the word `Status` in a line, if that is a label there. Nothing is an
/// empty text.
fn value_in(line: &str) -> Option<&str> {
    let line = line.trim_matches(|own: char| own == '_' || own.is_whitespace());
    let cells: Vec<_> = line.trim_matches('|').splitn(3, '|').collect();
    if let (true, [label, value]) = (line.starts_with('|'), &cells[..]) {
        let is_status = label.trim().eq_ignore_ascii_case(LABEL);
        return is_status.then(|| value.trim());
    }
    // The bytes stay where they are.
    let lower = line.to_ascii_lowercase();
    lower.match_indices(LABEL).find_map(|(place, _)| {
        let before = line[..place].trim_end();
        let before = match lower[..before.len()].strip_suffix("current") {
            Some(own) => own.trim_end(),
            None => before,
        };
        let is_label = before.is_empty() || before.ends_with(|own| "|·•,;.>-+–—([#".contains(own));
        let after = line[place + LABEL.len()..].trim_start_matches(['_', ' ', '\t']);
        if !is_label {
            return None;
        }
        if after.is_empty() && before.trim_matches(['#', '>', ' ']).is_empty() {
            return Some("");
        }
        let value = after.strip_prefix(':')?;
        let end = value.find(['|', '·']).unwrap_or(value.len());
        Some(value[..end].trim())
    })
}

/// The names of statuses that a title has in brackets or in capitals, such as `[proposed]`
/// or `OPEN`. Code says nothing.
pub fn in_title(title: &str, types: &[RecordType]) -> Vec<String> {
    let statuses = types.iter().flat_map(|own| &own.statuses);
    let statuses = statuses.map(|(_, own)| own.as_str());
    let known: Vec<_> = WORDS
        .iter()
        .map(|(_, own)| *own)
        .chain(statuses)
        .filter_map(letters)
        .collect();
    let is_known = |words: &str| letters(words).is_some_and(|own| known.contains(&own));
    let end = title.char_indices().nth(LONGEST_TITLE);
    let title = end.map_or(title, |(end, _)| &title[..end]);
    let mut found: Vec<String> = Vec::new();
    // What is between two backticks is every other part, but for an odd one at the end.
    for part in title.split('`').step_by(2) {
        let part = plain(part);
        let mut rest = part.as_str();
        while let Some(start) = rest.find(['(', '[']) {
            rest = &rest[start + 1..];
            let inner = &rest[..rest.find([')', ']']).unwrap_or(rest.len())];
            // Such as `superseded by D-012`, but not `open in a new tab`.
            let first = inner.split([' ', ',', ':', ';']).next().unwrap_or_default();
            let after = inner[first.len()..].trim_start();
            let goes_on = after.starts_with("by ") || !after.starts_with(char::is_alphabetic);
            if is_known(inner) || is_known(first) && goes_on {
                found.push(start_of(inner.trim()));
            }
        }
        let is_letter = |own: char| own.is_alphanumeric() || "'’-".contains(own);
        let words: Vec<_> = part
            .split(|own| !is_letter(own))
            .filter(|own| !own.is_empty())
            .collect();
        let is_capital = |own: &&str| *own == own.to_uppercase() && own.len() > 1;
        for start in 0..words.len() {
            // Such as `WON'T FIX`.
            for end in start + 1..=(start + 2).min(words.len()) {
                let own = &words[start..end];
                if own.iter().all(is_capital) && is_known(&own.join(" ")) {
                    found.push(own.join(" "));
                }
            }
        }
    }
    found.dedup();
    found
}

/// A text without the marks that only change how it looks.
fn plain(text: &str) -> String {
    text.replace(['*', '`'], "")
}

fn start_of(words: &str) -> String {
    let mut letters = words.chars();
    let mut start: String = letters.by_ref().take(LONGEST_WORDS).collect();
    if letters.next().is_some() {
        start.push('…');
    }
    start
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::default_types;

    fn heading(text: &str, status: &str) -> bool {
        Heading::new(text, &nouns(&default_types())).names(status)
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

    #[test]
    fn a_line_has_only_the_status() {
        for (line, value) in [
            ("Status: Superseded", "Superseded"),
            ("- **Status:** fixed.", "fixed"),
            ("* **Status**: ✅ Fixed\r\n", "✅ Fixed"),
            ("status : `open`", "open"),
            ("__Status:__ wont_fix", "wont_fix"),
            ("_Status_: open", "open"),
            ("Status: Tentative (a proposal)", "Tentative (a proposal)"),
        ] {
            assert_eq!(in_line(line).as_deref(), Some(value), "{line}");
        }
        for line in [
            "Status:",
            "Statuses: a",
            "HTTP status: 404",
            "The status: a",
            "Status",
        ] {
            assert_eq!(in_line(line), None, "{line}");
        }
        for words in ["✅ Fixed", "fixed", " FIXED "] {
            assert!(is_same("fixed", words), "{words}");
        }
        for words in [
            "❌ Fixed",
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

    #[test]
    fn whatever_an_entry_says_about_its_status_is_found() {
        for (text, expected) in [
            ("| **Status** | Superseded |", &["Superseded"][..]),
            ("| ID | Status | Owner |", &[]),
            ("Date: 2026-12-24 | Status: Superseded | x", &["Superseded"]),
            ("*2026* · **Status:** open · x", &["open"]),
            ("> Current status: open", &["open"]),
            ("### Status\n\nProposed\n\nx", &["Proposed"]),
            ("**Status:**\nProposed", &["Proposed"]),
            ("  - Status: open\nStatus: fixed", &["open", "fixed"]),
            ("The HTTP status: 404", &[]),
            ("Its status is open", &[]),
            ("Status", &[]),
        ] {
            assert_eq!(mentioned(text.lines()), expected, "{text}");
        }
    }

    #[test]
    fn a_title_names_a_status_in_brackets_or_capitals() {
        let types = default_types();
        for (title, expected) in [
            ("A · [proposed] · 2026", &["proposed"][..]),
            ("A (Superseded by D-002)", &["Superseded by D-002"]),
            ("A. OPEN — central risk", &["OPEN"]),
            ("WON'T FIX: a", &["WON'T FIX"]),
            ("**A** (**fixed**)", &["fixed"]),
            ("An open file (open in a new tab)", &[]),
            ("Use `OPEN` and [Nell]", &[]),
            ("Opened (or not)", &[]),
        ] {
            assert_eq!(in_title(title, &types), expected, "{title}");
        }
    }
}
