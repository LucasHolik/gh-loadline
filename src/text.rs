//! Prepares values for printing.

/// Makes text from the repository, the file system or Git safe to print, by
/// escaping every character that could alter the terminal, start a new line or
/// change the order in which text is shown (E-006).
pub fn printable(text: &str) -> String {
    let mut safe = String::with_capacity(text.len());
    for character in text.chars() {
        if is_unsafe(character) {
            safe.extend(character.escape_default());
        } else {
            safe.push(character);
        }
    }
    safe
}

/// Whether a character could alter the terminal, start a new line or change the
/// order in which text is shown.
pub fn is_unsafe(character: char) -> bool {
    character.is_control()
        || matches!(
            character,
            // Unicode line and paragraph separators.
            '\u{2028}' | '\u{2029}'
            // Bidirectional controls, which can make text read as something else.
            | '\u{061c}' | '\u{200e}' | '\u{200f}'
            | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
        )
}

/// How many items are named in one list, to keep the output short.
const MOST_NAMED: usize = 3;

/// Such as `1 token` or `2,000 tokens`.
pub fn count(number: usize, unit: &str) -> String {
    let plural = if number == 1 { "" } else { "s" };
    format!("{} {unit}{plural}", thousands(number))
}

/// Names the first few items, and counts the rest.
pub fn list<T>(items: &[T], describe: impl Fn(&T) -> String) -> String {
    list_at_most(MOST_NAMED, items, describe)
}

/// Names up to this many items, and counts the rest.
pub fn list_at_most<T>(most: usize, items: &[T], describe: impl Fn(&T) -> String) -> String {
    let named: Vec<_> = items.iter().take(most).map(describe).collect();
    list_and_more(&named, items.len().saturating_sub(most))
}

/// Names all of these, and says how many more there are.
pub fn list_and_more(named: &[String], more: usize) -> String {
    let mut list = named.join(", ");
    if more > 0 {
        list.push_str(&format!(" and {} more", thousands(more)));
    }
    list
}

/// Such as `a, b and c`, or `a, b, c and 2 more`, for use in a sentence.
pub fn list_in_words<T>(items: &[T], describe: impl Fn(&T) -> String) -> String {
    let mut named: Vec<_> = items.iter().take(MOST_NAMED).map(describe).collect();
    if items.len() > MOST_NAMED {
        named.push(format!("{} more", thousands(items.len() - MOST_NAMED)));
    }
    let last = named.pop().unwrap_or_default();
    if named.is_empty() {
        last
    } else {
        format!("{} and {last}", named.join(", "))
    }
}

/// Finds the lines of places in a text, going forward through it once.
pub struct Lines<'t> {
    text: &'t str,
    /// The last place that was asked for, in bytes, and its line.
    place: usize,
    line: usize,
}

impl<'t> Lines<'t> {
    pub fn new(text: &'t str) -> Self {
        Self {
            text,
            place: 0,
            line: 1,
        }
    }

    /// The line of a place, counting from 1. It must not come before the last one.
    pub fn at(&mut self, place: usize) -> usize {
        let passed = self.text.as_bytes()[self.place..place].iter();
        self.line += passed.filter(|&&byte| byte == b'\n').count();
        self.place = place;
        self.line
    }
}

/// The most characters of a value that a message repeats.
const LONGEST_EXCERPT: usize = 80;

/// Text from a file, for use inside a sentence. It is safe to print, and cut
/// short if it is long.
pub fn excerpt(text: &str) -> String {
    let mut characters = text.chars();
    let mut start: String = characters.by_ref().take(LONGEST_EXCERPT).collect();
    if characters.next().is_some() {
        start.push('…');
    }
    printable(&start)
}

/// A command that finds a text in every file, in backticks. Nothing if it has characters
/// that matter to a shell, because people paste it into one.
pub fn how_to_find(text: &str) -> Option<String> {
    let is_plain = |letter: char| letter.is_alphanumeric() || "-_.".contains(letter);
    let is_plain = !text.starts_with('-') && text.chars().all(is_plain);
    is_plain.then(|| format!("`git grep --untracked -nF {text}`"))
}

/// The choice that an unknown word was probably meant to be: the same in other
/// letter case, or with one or two mistakes.
pub fn nearest<'a>(unknown: &str, choices: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    const MOST_MISTAKES: usize = 2;
    let length = unknown.chars().count();
    let nearest = choices
        .into_iter()
        // Comparing takes long if the word does, and is of no use here.
        .filter(|choice| choice.chars().count().abs_diff(length) <= MOST_MISTAKES)
        .map(|choice| {
            (
                distance(&unknown.to_lowercase(), &choice.to_lowercase()),
                choice,
            )
        })
        .min();
    nearest
        .filter(|&(distance, _)| distance <= MOST_MISTAKES)
        .map(|(_, choice)| choice)
}

/// How many characters to add, remove or replace to turn one text into another.
fn distance(from: &str, to: &str) -> usize {
    let mut row: Vec<usize> = (0..=to.chars().count()).collect();
    for (above, from) in from.chars().enumerate() {
        let mut diagonal = above;
        row[0] = above + 1;
        for (left, to) in to.chars().enumerate() {
            let replaced = diagonal + usize::from(from != to);
            diagonal = row[left + 1];
            row[left + 1] = replaced.min(diagonal + 1).min(row[left] + 1);
        }
    }
    row[row.len() - 1]
}

/// Formats a size in bytes as `12.3 MiB`, rounded up so that a file just over a
/// limit does not seem to be at it.
pub fn mebibytes(bytes: u64) -> String {
    let tenths = (u128::from(bytes) * 10).div_ceil(1 << 20);
    format!("{}.{} MiB", tenths / 10, tenths % 10)
}

/// Formats a number with thousands separators, such as `12,345`.
pub fn thousands(number: usize) -> String {
    let digits = number.to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    grouped
}

#[cfg(test)]
mod tests {
    use super::{excerpt, list_in_words, mebibytes, nearest, printable, thousands};

    #[test]
    fn printable_leaves_ordinary_text_alone() {
        let text = r"C:\Users\Zoë\日本語 notes 🚢 'quoted'.md";
        assert_eq!(printable(text), text);
    }

    #[test]
    fn printable_escapes_control_characters() {
        assert_eq!(printable("a\x1b[31mb\x07"), r"a\u{1b}[31mb\u{7}");
        assert_eq!(printable("a\r\nb\tc\x7f"), r"a\r\nb\tc\u{7f}");
        // The single-character form of ESC [.
        assert_eq!(printable("\u{9b}31m"), r"\u{9b}31m");
    }

    #[test]
    fn printable_escapes_characters_that_reorder_or_split_lines() {
        assert_eq!(printable("a\u{202e}dm.b"), r"a\u{202e}dm.b");
        assert_eq!(printable("\u{2066}\u{200f}"), r"\u{2066}\u{200f}");
        assert_eq!(printable("a\u{2028}b"), r"a\u{2028}b");
    }

    #[test]
    fn thousands_are_separated() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1_000), "1,000");
        assert_eq!(thousands(123_456), "123,456");
        assert_eq!(thousands(1_234_567), "1,234,567");
    }

    #[test]
    fn a_list_in_words_ends_with_and() {
        let words = |items: &[&str]| list_in_words(items, |item| (*item).to_owned());
        assert_eq!(words(&["a"]), "a");
        assert_eq!(words(&["a", "b"]), "a and b");
        assert_eq!(words(&["a", "b", "c"]), "a, b and c");
        assert_eq!(words(&["a", "b", "c", "d", "e"]), "a, b, c and 2 more");
    }

    #[test]
    fn an_excerpt_is_short_and_safe() {
        assert_eq!(excerpt("a\x1b"), r"a\u{1b}");
        assert_eq!(excerpt(&"é".repeat(80)), "é".repeat(80));
        assert_eq!(excerpt(&"é".repeat(81)), "é".repeat(80) + "…");
    }

    #[test]
    fn only_a_similar_word_is_the_nearest() {
        let choices = ["open", "Accepted", "fixed"];
        assert_eq!(nearest("OPEN", choices), Some("open"));
        assert_eq!(nearest("acepted", choices), Some("Accepted"));
        assert_eq!(nearest("fix", choices), Some("fixed"));
        assert_eq!(nearest("done", choices), None);
        assert_eq!(nearest(&"open".repeat(1_000_000), choices), None);
    }

    #[test]
    fn mebibytes_are_rounded_up() {
        assert_eq!(mebibytes(10 << 20), "10.0 MiB");
        assert_eq!(mebibytes((10 << 20) + 1), "10.1 MiB");
        assert_eq!(mebibytes(u64::MAX), "17592186044416.0 MiB");
    }
}
