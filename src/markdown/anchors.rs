//! The names that GitHub gives to the headings of a file, for links such as `#context`.

use std::collections::HashMap;

/// Names the headings of one file, in their order.
#[derive(Default)]
pub struct Anchors {
    /// How often a number was added to each name, also to one that had to have another.
    numbers: HashMap<String, usize>,
}

impl Anchors {
    /// Names the next heading, given its text without marks. Another one with the same
    /// text gets a number: `context`, then `context-1`.
    pub fn name(&mut self, text: &str) -> String {
        let text = text.trim().to_lowercase();
        let letters = text.chars().filter(|&own| is_kept(own));
        let plain: String = letters
            .map(|own| if own == ' ' { '-' } else { own })
            .collect();
        let mut name = plain.clone();
        // The text of a heading may itself end in a number, as in `Context 1`.
        while self.numbers.contains_key(&name) {
            let number = self.numbers.entry(plain.clone()).or_default();
            *number += 1;
            name = format!("{plain}-{number}");
        }
        self.numbers.insert(name.clone(), 0);
        name
    }
}

/// Whether GitHub keeps a character: letters, digits, marks on letters, `_`, `-` and
/// spaces. The standard library cannot tell marks from punctuation that is not English.
/// Both are kept, so the name of a heading with such punctuation is one that no link has.
fn is_kept(letter: char) -> bool {
    let is_symbol = matches!(
        letter,
        '\u{80}'..='\u{bf}' | '×' | '÷'
            | '\u{2000}'..='\u{20cf}'
            // Marks around another character, as in the emoji of a digit, are in between.
            | '\u{2100}'..='\u{2bff}'
            | '\u{3000}'..='\u{3029}'
            | '\u{3030}'..='\u{303f}'
            | '\u{fe10}'..='\u{fe1f}'
            | '\u{fe30}'..='\u{fe6f}'
            | '\u{feff}'..='\u{ff0f}'
            | '\u{ff1a}'..='\u{ffef}'
            | '\u{1f000}'..='\u{1faff}'
    );
    match letter {
        ' ' | '-' | '_' => true,
        _ if letter.is_ascii() => letter.is_ascii_alphanumeric(),
        _ => letter.is_alphabetic() || !is_symbol,
    }
}

#[cfg(test)]
mod tests {
    use super::Anchors;

    fn names<const N: usize>(texts: [&str; N]) -> [String; N] {
        let mut anchors = Anchors::default();
        texts.map(|own| anchors.name(own))
    }

    /// The results of `github-slugger` 2.0.0, which does as GitHub does.
    #[test]
    fn names_are_those_of_github() {
        for (text, name) in [
            ("Context", "context"),
            ("What is `a_b`, and why?", "what-is-a_b-and-why"),
            ("A - B", "a---b"),
            ("A  B\tC\nD", "a--bcd"),
            ("C++ & C#", "c--c"),
            ("Über Ärger 日本語", "über-ärger-日本語"),
            ("Cafe\u{301}", "cafe\u{301}"),
            ("ก่า", "ก่า"),
            ("½ of 5² ①", "-of-5-"),
            ("“Quoted” – so…", "quoted--so"),
            ("⚠️ Careful", "\u{fe0f}-careful"),
            ("1️⃣ First", "1\u{fe0f}\u{20e3}-first"),
            ("🎉 Done 👩‍💻", "-done-"),
            ("！全角：１", "全角１"),
            ("!!!", ""),
        ] {
            assert_eq!(names([text]), [name], "{text:?}");
        }
    }

    #[test]
    fn a_name_is_given_once() {
        let given = names(["Context", "Context", "context!", "Other", "other"]);
        let expected = ["context", "context-1", "context-2", "other", "other-1"];
        assert_eq!(given, expected);
        // The number is in the text of the heading here.
        let given = names(["Echo", "Echo", "Echo 1", "Echo-1", "Echo"]);
        assert_eq!(given, ["echo", "echo-1", "echo-1-1", "echo-1-2", "echo-2"]);
        let given = names(["Echo 1", "Echo", "Echo", "Echo"]);
        assert_eq!(given, ["echo-1", "echo", "echo-2", "echo-3"]);
    }
}
