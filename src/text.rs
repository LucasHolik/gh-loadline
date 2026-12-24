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

fn is_unsafe(character: char) -> bool {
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
    use super::{printable, thousands};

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
}
