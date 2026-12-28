//! The block that tells agents about Loadline, and its place in a file whose other text
//! belongs to people.

use std::ops::Range;

use crate::markdown::{self, Markdown};
use crate::text::{Lines, excerpt, list_in_words};

/// Agents load it in every session, so each word has to be worth it. It must be true in a
/// repository without any record too.
const TEXT: &str = "\
<!-- loadline start. `loadline init` writes this block and replaces it whole. Text outside it is safe. -->

## Loadline

The command `loadline` keeps the documents that agents rely on here small, linked and current. If it is missing, use `gh loadline` instead, or see https://github.com/LucasHolik/gh-loadline for how to install it.

- Before you write a change, run `loadline context <path>` for each file or folder and read the decisions, bugs and edge cases that apply there.
- Before you commit, run `loadline check`, and correct what it reports.
- To record a decision that is made, run `loadline new decision \"<title>\" --path \"<file>\" --status accepted`. For a bug or edge case, use `bug` or `edge-case`, without `--status`. Then write the text in the file that it prints.
- If a file is too long, shorten it. Never raise a limit in loadline.toml or a number in loadline-baseline.toml unless a person agrees.

<!-- loadline end -->";

const START: &str = "start";
const END: &str = "end";

/// A text with the block in it.
pub struct Placed {
    pub text: String,
    /// The lines of the block that was there and that are gone. Nothing if none was.
    lost: Option<Vec<String>>,
    /// Whether the block that was there differs only in blank lines.
    is_same_text: bool,
}

impl Placed {
    /// What to say about the block that was there and was replaced. Nothing if none was.
    pub fn explain_replaced(&self) -> Option<String> {
        let lost = self.lost.as_ref()?;
        if self.is_same_text {
            let text = "only blank lines in the block of Loadline were changed, and its text is \
                        the same";
            return Some(text.to_owned());
        }
        Some(explain_lost(lost))
    }
}

/// One of the two marks around the block, each on a line of its own.
struct Mark {
    name: &'static str,
    line: usize,
    /// The line that has it, without its end.
    range: Range<usize>,
    /// Why it cannot be used, to complete "it is".
    problem: Option<&'static str>,
}

/// Puts the block into the text of a file, in the place of the one that is there, or else
/// at the end. Nothing else in the text changes. Nothing if the block is there as it
/// should be. The error starts with the name of the file, and is safe to print.
pub fn place(name: &str, text: &str) -> Result<Option<Placed>, String> {
    let line_end = match text.find('\n') {
        Some(end) if text[..end].ends_with('\r') => "\r\n",
        _ => "\n",
    };
    let block = TEXT.replace('\n', line_end);
    let marks = find_marks(text);
    let mut is_same_text = false;
    let (new, start, lost) = match &marks[..] {
        [] => {
            let bare = text.trim_start_matches('\u{feff}');
            let mut new = text.to_owned();
            if !bare.is_empty() {
                let last_line = bare.strip_suffix('\n').map(|own| {
                    let start = own.rfind('\n').map_or(0, |end| end + 1);
                    own[start..].trim()
                });
                match last_line {
                    Some("") => {}
                    Some(_) => new.push_str(line_end),
                    None => new.extend([line_end, line_end]),
                }
            }
            let start = new.len();
            new.push_str(&block);
            // The file ends as it did.
            if bare.is_empty() || bare.ends_with('\n') {
                new.push_str(line_end);
            }
            (new, start, None)
        }
        [first, last] if is_pair(first, last) => {
            let old = &text[first.range.start..last.range.end];
            if old.replace("\r\n", "\n") == TEXT {
                return Ok(None);
            }
            is_same_text = has_same_text(old, TEXT);
            let inner = text[first.range.end..last.range.start].lines();
            let is_lost = |own: &&str| !own.is_empty() && !TEXT.lines().any(|new| new == *own);
            let lost = inner.map(str::trim_end).filter(is_lost).map(str::to_owned);
            let mut new = text[..first.range.start].to_owned();
            new.push_str(&block);
            new.push_str(&text[last.range.end..]);
            (new, first.range.start, Some(lost.collect()))
        }
        _ => return Err(explain_marks(name, &marks)),
    };
    // Nothing in the block goes on after it, because its last line is a whole HTML comment.
    if let Some(around) = markdown::cut_through(&new, start) {
        let line = Lines::new(&new).at(around);
        return Err(format!(
            "{name}:{line}: something starts here and never ends, such as a code block between \
             fences or an HTML comment, so agents might not read the block of Loadline below it as \
             text. Close it, then run `loadline init` again. Nothing was changed."
        ));
    }
    Ok(Some(Placed {
        text: new,
        lost,
        is_same_text,
    }))
}

/// Where the lines of the block are in a text. Nothing if it has none, or if nobody can tell
/// where it ends, because its marks are broken.
pub fn range_in(text: &str) -> Option<Range<usize>> {
    // Hardly any text has one, and to look for its marks takes time.
    if !text.contains("loadline") {
        return None;
    }
    let [first, last] = &find_marks(text)[..] else {
        return None;
    };
    let after = &text[last.range.end..];
    let line_end = after.find('\n').map_or(after.len(), |own| own + 1);
    is_pair(first, last).then(|| first.range.start..last.range.end + line_end)
}

fn find_marks(text: &str) -> Vec<Mark> {
    let markdown = Markdown::parse(text);
    let mut lines = Lines::new(text);
    let mut marks = Vec::new();
    for (place, opening) in text.match_indices("<!--") {
        let is_space = |letter: char| letter == ' ' || letter == '\t';
        let rest = text[place + opening.len()..].trim_start_matches(is_space);
        let Some(rest) = rest.strip_prefix("loadline") else {
            continue;
        };
        let word = rest.trim_start_matches(is_space);
        let ends = |own: &str| !own.starts_with(|next: char| next.is_alphanumeric());
        let is_word = |own: &&str| word.strip_prefix(own).is_some_and(ends);
        let Some(name) = [START, END].into_iter().find(is_word) else {
            continue;
        };
        let start = text[..place].rfind('\n').map_or(0, |end| end + 1);
        // A byte order mark is not a part of the line.
        let start = start.max(text.len() - text.trim_start_matches('\u{feff}').len());
        let end = text[place..]
            .find('\n')
            .map_or(text.len(), |own| place + own);
        let line = text[start..end].trim_end();
        let is_first = text[start..place].trim().is_empty();
        let problem = if markdown.is_code(place) {
            // In a sentence, it is only mentioned.
            if !is_first {
                continue;
            }
            Some("in a code block")
        } else if !is_first || line.find("-->") != line.len().checked_sub(3) {
            Some("not alone on its line")
        } else {
            None
        };
        marks.push(Mark {
            name,
            line: lines.at(place),
            range: start..start + line.len(),
            problem,
        });
    }
    marks
}

/// Whether these are the marks around one whole block.
fn is_pair(first: &Mark, last: &Mark) -> bool {
    let is_usable = first.problem.is_none() && last.problem.is_none();
    is_usable && [first.name, last.name] == [START, END]
}

/// Says what is wrong with the marks, and what to do.
fn explain_marks(name: &str, marks: &[Mark]) -> String {
    let named = list_in_words(marks, |own| {
        let problem = own.problem.map(|problem| format!(", which is {problem}"));
        let problem = problem.unwrap_or_default();
        format!("the {} mark on line {}{problem}", own.name, own.line)
    });
    let line = marks.first().map_or(1, |own| own.line);
    let last = TEXT.lines().next_back().unwrap_or_default();
    format!(
        "{name}:{line}: the block of Loadline should be between one start mark and one end mark, \
         each alone on its line and not in code. This file has {named}. If the block is still \
         whole, correct the marks. The last one is `{last}`. Otherwise, remove every mark and what \
         is left of the block, and `loadline init` adds a new one. Nothing was changed."
    )
}

/// Whether two texts have the same lines in the same order, apart from blank ones.
fn has_same_text(one: &str, other: &str) -> bool {
    let is_text = |own: &&str| !own.trim().is_empty();
    let lines = one.lines().filter(is_text);
    lines.eq(other.lines().filter(is_text))
}

/// Says that the text of a block was replaced, given the lines that are gone.
fn explain_lost(lost: &[String]) -> String {
    const MOST_SHOWN: usize = 10;
    let mut text = "its block had other text, from somebody who edited it or from another version \
                    of Loadline. All of it was replaced, as its start mark says."
        .to_owned();
    if !lost.is_empty() {
        text.push_str(
            " Put what you want to keep outside the marks. `git diff` shows the old text if it was \
             committed or staged. These lines are gone:",
        );
        for line in lost.iter().take(MOST_SHOWN) {
            text.push_str(&format!("\n    {}", excerpt(line)));
        }
        if lost.len() > MOST_SHOWN {
            text.push_str(&format!("\n    and {} more", lost.len() - MOST_SHOWN));
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placed(text: &str) -> String {
        let placed = place("a.md", text).unwrap().unwrap();
        // A second time, there is nothing to do.
        assert!(place("a.md", &placed.text).unwrap().is_none(), "{text:?}");
        placed.text
    }

    #[test]
    fn it_goes_at_the_end_and_nothing_else_changes() {
        for (before, between, after) in [
            ("", "", "\n"),
            ("\u{feff}", "", "\n"),
            ("# A\n", "\n", "\n"),
            ("# A\n\n", "", "\n"),
            ("# A", "\n\n", ""),
            ("- a\n  - b\n", "\n", "\n"),
            ("```\ncode\n```\n", "\n", "\n"),
            ("<details>\n", "\n", "\n"),
            ("| a |\n| - |\n| b |\n", "\n", "\n"),
            ("---\na: b\n---\n", "\n", "\n"),
        ] {
            let expected = format!("{before}{between}{TEXT}{after}");
            assert_eq!(placed(before), expected, "{before:?}");
            let with_returns = |text: &str| text.replace('\n', "\r\n");
            if before.contains('\n') {
                assert_eq!(placed(&with_returns(before)), with_returns(&expected));
            }
        }
    }

    #[test]
    fn only_what_is_between_the_marks_is_replaced() {
        for (before, after) in [("", ""), ("\u{feff}# A\n", "\n# B"), ("a\n\n", "\n\nb\n")] {
            let old = "<!-- loadline start (old) -->\nMine.\n<!--loadline end-->";
            let text = format!("{before}{old}{after}");
            assert_eq!(placed(&text), format!("{before}{TEXT}{after}"));
            let lost = place("a.md", &text).unwrap().unwrap().lost.unwrap();
            assert_eq!(lost, ["Mine."]);
        }
    }

    #[test]
    fn only_a_block_with_the_same_text_is_said_to_have_it() {
        let bare = TEXT.replace("\n\n", "\n");
        let deleted = TEXT.lines().filter(|own| !own.starts_with("- If a file"));
        for (old, is_same) in [
            (bare.clone(), true),
            (TEXT.replace("\n\n", "\n \t\n\n\n"), true),
            (bare.replace('\n', "\r\n"), true),
            (deleted.collect::<Vec<_>>().join("\n"), false),
            (
                bare.replace("## Loadline", "## Loadline\n## Loadline"),
                false,
            ),
            (bare.replace("## Loadline", "## Loadline  "), false),
            (bare.replace("## Loadline", "## Loadline\nMine."), false),
            (bare.replace("start. ", "start, "), false),
        ] {
            let placed = place("a.md", &old).unwrap().unwrap();
            let text = placed.explain_replaced().unwrap();
            assert_eq!(text.starts_with("only blank lines"), is_same, "{old}");
            assert_eq!(text.starts_with("its block had other"), !is_same, "{old}");
        }
        let added = place("a.md", "a").unwrap().unwrap();
        assert!(added.explain_replaced().is_none());
    }

    /// Whoever writes about the marks in a sentence does not mean them.
    #[test]
    fn a_mark_that_is_only_mentioned_is_none() {
        let text = "Leave `<!-- loadline start -->` alone, and <!-- loadlines end --> too.\n";
        assert_eq!(placed(text), format!("{text}\n{TEXT}\n"));
    }

    #[test]
    fn marks_that_cannot_be_used_are_named() {
        let (start, end) = ("<!-- loadline start -->\n", "<!-- loadline end -->\n");
        for (text, expected) in [
            (format!("a\n{start}b\n"), "a.md:2: "),
            (format!("a\n{end}"), "has the end mark on line 2."),
            (
                format!("{end}{start}"),
                "has the end mark on line 1 and the start mark on line 2.",
            ),
            (
                format!("{start}{start}{end}"),
                "the start mark on line 1, the start mark on line 2 and the end mark on line 3.",
            ),
            (
                format!("{start}{end}{start}{end}"),
                "the end mark on line 2, the start mark on line 3 and 1 more.",
            ),
            (
                format!("```\n{start}{end}```\n"),
                "the start mark on line 2, which is in a code block",
            ),
            (
                format!("{start}b {end}"),
                "the end mark on line 2, which is not alone on its line",
            ),
            (
                format!("{start}<!-- loadline end --> b\n"),
                "the end mark on line 2, which is not alone",
            ),
            (
                format!("> {start}> {end}"),
                "the start mark on line 1, which is not alone",
            ),
        ] {
            let error = place("a.md", &text).err().unwrap();
            assert!(error.contains(expected), "{error}");
            assert!(error.ends_with("Nothing was changed."), "{error}");
        }
    }

    #[test]
    fn it_is_never_added_where_it_would_not_be_read() {
        let block = "<!-- loadline start -->\nold\n<!-- loadline end -->\n";
        for (text, line) in [
            ("# A\n\n```sh\nls\n", 3),
            ("~~~\n```\n", 1),
            ("a\n\n<!-- todo\nb\n", 3),
            ("a\n<pre>\nb\n\nc\n", 2),
            ("<!--\nb\n", 1),
        ] {
            for text in [text.to_owned(), format!("{text}\n{block}")] {
                let error = place("a.md", &text).err().unwrap();
                let is_known = error.starts_with(&format!("a.md:{line}: something starts here"))
                    || error.contains("which is in a code block");
                assert!(is_known, "{text:?}: {error}");
            }
        }
    }
}
