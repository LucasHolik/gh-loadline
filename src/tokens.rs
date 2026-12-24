//! Estimates how many tokens a file costs an agent to load.

pub const CHARACTERS_PER_TOKEN: usize = 4;
/// How much of a file is needed for `is_binary`. Git searches as much.
pub const BINARY_SAMPLE: usize = 8_000;

/// Estimates the tokens in a file's contents: characters divided by 4, rounded
/// up. Line endings, a byte order mark and invalid UTF-8 are counted so that
/// the same commit gives the same result on every platform (D-004).
pub fn estimate(contents: &[u8]) -> usize {
    let contents = contents.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(contents);
    let characters = match std::str::from_utf8(contents) {
        // Nearly every file, and much faster than going through the chunks.
        Ok(text) => text.chars().count(),
        Err(_) => contents
            .utf8_chunks()
            .map(|chunk| {
                let replacement = usize::from(!chunk.invalid().is_empty());
                chunk.valid().chars().count() + replacement
            })
            .sum(),
    };
    // Most files have none, which is quicker to find out than to count.
    let pairs = if contents.contains(&b'\r') {
        contents.windows(2).filter(|pair| pair == b"\r\n").count()
    } else {
        0
    };
    (characters - pairs).div_ceil(CHARACTERS_PER_TOKEN)
}

/// Whether contents are binary rather than text, by the rule that Git uses.
pub fn is_binary(contents: &[u8]) -> bool {
    contents[..contents.len().min(BINARY_SAMPLE)].contains(&0)
}

#[cfg(test)]
mod tests {
    use super::{estimate, is_binary};

    #[test]
    fn rounds_up() {
        assert_eq!(estimate(b""), 0);
        assert_eq!(estimate(b"a"), 1);
        assert_eq!(estimate(b"abcd"), 1);
        assert_eq!(estimate(b"abcde"), 2);
    }

    #[test]
    fn counts_characters_rather_than_bytes() {
        assert_eq!(estimate("日本語é".as_bytes()), 1);
        assert_eq!(estimate("🚢🚢🚢🚢🚢".as_bytes()), 2);
    }

    #[test]
    fn counts_crlf_as_one_character() {
        assert_eq!(estimate(b"a\r\nb\r\n"), estimate(b"a\nb\n"));
        assert_eq!(estimate(b"\r\n\r\n\r\n\r\n"), 1);
        // Only the pair is special.
        assert_eq!(estimate(b"\r\r\r\r\n"), 1);
        assert_eq!(estimate(b"\n\r\n\r\n\r"), 1);
        assert_eq!(estimate(b"\r\r\r\r\r\n"), 2);
    }

    #[test]
    fn ignores_only_a_leading_byte_order_mark() {
        assert_eq!(estimate("\u{feff}".as_bytes()), 0);
        assert_eq!(estimate("\u{feff}abcd".as_bytes()), 1);
        assert_eq!(estimate("abcd\u{feff}".as_bytes()), 2);
    }

    #[test]
    fn only_the_start_shows_whether_contents_are_binary() {
        let mut contents = vec![b'x'; 9_000];
        contents[8_000] = 0;
        assert!(!is_binary(&contents));
        contents[7_999] = 0;
        assert!(is_binary(&contents));
    }

    /// The definition is the text with invalid sequences replaced and line
    /// endings made the same. This tries every order of the bytes that are
    /// awkward for a faster way to count it.
    #[test]
    fn counts_the_same_as_the_plain_definition() {
        let pieces = [
            &b"a"[..],
            b"\r",
            b"\n",
            b"\xEF\xBB\xBF",
            // Two whole characters, and the start of each.
            b"\xC3\xA9",
            b"\xF0\x9F\x9A\xA2",
            b"\xC3",
            b"\xF0\x9F",
            // Never valid.
            b"\xFF",
            b"\0",
        ];
        for number in 0..pieces.len().pow(5) {
            let mut contents = Vec::new();
            let mut rest = number;
            for _ in 0..5 {
                contents.extend(pieces[rest % pieces.len()]);
                rest /= pieces.len();
            }
            // Three more places, so that each character changes the estimate
            // for one of them.
            for length in contents.len()..contents.len() + 4 {
                contents.resize(length, b'x');
                let text = String::from_utf8_lossy(&contents).replace("\r\n", "\n");
                let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
                let expected = text.chars().count().div_ceil(4);
                assert_eq!(estimate(&contents), expected, "{contents:?}");
            }
        }
    }

    #[test]
    fn counts_each_invalid_sequence_once() {
        assert_eq!(estimate(b"\xff\xff\xff\xff"), 1);
        assert_eq!(estimate(b"\xff\xff\xff\xff\xff"), 2);
        // A character cut short is one sequence, however many bytes are left.
        assert_eq!(estimate(b"abc\xf0\x9f\x9a"), 1);
        for contents in [&b"a\xffb\r\n\xf0\x9f"[..], b"\xc3\r\n\xe2\x82abc\x80\x80"] {
            let lossy = String::from_utf8_lossy(contents).replace("\r\n", "\n");
            assert_eq!(estimate(contents), lossy.chars().count().div_ceil(4));
        }
    }
}
