//! Finds the blocks that a Markdown text is made of, for whoever changes the white space
//! in it.

use std::ops::Range;

use pulldown_cmark::{Event, Parser, Tag, TagEnd};

use super::options;

/// The blocks of a text without frontmatter.
#[derive(Default)]
pub struct Blocks {
    /// Those that are in no other, in order, each on lines of its own. The ranges have no
    /// white space at either end.
    pub outermost: Vec<(Kind, Range<usize>)>,
    /// Every table, in order, also one in a quote or a list.
    pub tables: Vec<Range<usize>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Paragraph,
    Html,
    /// Definitions of links with nothing else between them, also those without effect.
    Definitions,
    Other,
}

impl Blocks {
    /// Nothing if it is not certain where one ends and the next starts.
    pub fn of(text: &str) -> Option<Self> {
        let mut found = Self::default();
        // Each with where the last thing in it ends that is no list or item.
        let mut all: Vec<(Kind, Range<usize>, usize)> = Vec::new();
        let mut depth = 0;
        for (event, range) in Parser::new_ext(text, options()).into_offset_iter() {
            let kind = match event {
                Event::Start(Tag::Paragraph) => Kind::Paragraph,
                Event::Start(Tag::HtmlBlock) => Kind::Html,
                _ => Kind::Other,
            };
            if depth == 0 {
                all.push((kind, range.clone(), range.start));
            }
            let is_list = matches!(
                event,
                Event::Start(Tag::List(_) | Tag::Item) | Event::End(TagEnd::List(_) | TagEnd::Item)
            );
            if let Some((_, _, last)) = all.last_mut().filter(|_| !is_list) {
                *last = range.end.max(*last);
            }
            match event {
                Event::Start(Tag::Table(_)) => {
                    found.tables.push(range);
                    depth += 1;
                }
                Event::Start(_) => depth += 1,
                Event::End(_) => depth -= 1,
                _ => {}
            }
        }

        // The parser says nothing about definitions, so they are what is left.
        let mut end = 0;
        all.push((Kind::Other, text.len()..text.len(), text.len()));
        for (kind, range, last) in all {
            let own = range.start..without_definitions(text, last..range.end);
            let own = without_space(text, own);
            text.get(end..own.start)?;
            let left = without_space(text, end..own.start);
            if !left.is_empty() {
                if !text[left.clone()].starts_with('[') {
                    return None;
                }
                found.outermost.push((Kind::Definitions, left));
            }
            end = own.end;
            found.outermost.push((kind, own));
        }
        found.outermost.pop();
        let is_apart = |own: &[(Kind, Range<usize>)]| {
            text[own[0].1.end..own[1].1.start].contains(['\n', '\r'])
        };
        found.outermost.windows(2).all(is_apart).then_some(found)
    }
}

/// Whether two texts without frontmatter are the same to readers. White space that has no
/// meaning may differ.
pub fn reads_alike(text: &str, other: &str) -> bool {
    Parser::new_ext(text, options()).eq(Parser::new_ext(other, options()))
}

/// Finds where a block ends, given what comes after the last thing in it. For the parser,
/// definitions right below a list are a part of it, but those in an item have an indent.
fn without_definitions(text: &str, after: Range<usize>) -> usize {
    let mut marks = text[after.clone()].match_indices('[');
    let first = marks.find(|(at, _)| text[..after.start + at].ends_with(['\n', '\r']));
    first.map_or(after.end, |(at, _)| after.start + at)
}

fn without_space(text: &str, range: Range<usize>) -> Range<usize> {
    let own = &text[range.clone()];
    let start = range.start + own.len() - own.trim_ascii_start().len();
    start..start + own.trim_ascii().len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_are_found_with_the_definitions_between_them() {
        let text = "[a]: b\n[a]: c 'd\ne'\nf\n# g\n- h\n\n  [i]: j\n\n> k\n<!-- l -->\n\n    m\n\n\n[n]: o\n";
        let found = Blocks::of(text).unwrap().outermost.into_iter();
        let found: Vec<_> = found.map(|(kind, own)| (kind, &text[own])).collect();
        let expected = [
            (Kind::Definitions, "[a]: b\n[a]: c 'd\ne'"),
            (Kind::Paragraph, "f"),
            (Kind::Other, "# g"),
            (Kind::Other, "- h\n\n  [i]: j"),
            (Kind::Other, "> k"),
            (Kind::Html, "<!-- l -->"),
            (Kind::Other, "m"),
            (Kind::Definitions, "[n]: o"),
        ];
        assert_eq!(found, expected);
        // Those in an item belong to it.
        let text = "- # a\n  [b]: c\n[d]: e\n[f]: g\n1. # h\n[i]: j";
        let found = Blocks::of(text).unwrap().outermost.into_iter();
        let found: Vec<_> = found.map(|(_, own)| &text[own]).collect();
        assert_eq!(
            found,
            ["- # a\n  [b]: c", "[d]: e\n[f]: g", "1. # h", "[i]: j"]
        );
        assert!(Blocks::of(" \n").unwrap().outermost.is_empty());
    }

    #[test]
    fn tables_are_found_wherever_they_are() {
        let table = "| a |\n| - |";
        let text = format!("{table}\n\n> - | b |\n>   | - |\n\n```\n{table}\n```\n");
        let found = Blocks::of(&text).unwrap().tables.into_iter();
        let found: Vec<_> = found.map(|own| text[own].trim_end()).collect();
        assert_eq!(found, [table, "| b |\n>   | - |"]);
    }

    #[test]
    fn only_white_space_without_a_meaning_reads_alike() {
        for (text, other, expected) in [
            ("a\n- b", "a\n\n- b", true),
            ("| a |\n| - |", "| a   |\n| --- |", true),
            ("a\nb", "a\n\nb", false),
            ("- a\n- b", "- a\n\n- b", false),
            ("[a]\n\n[a]: b", "[a]\n\n[a]: c", false),
            ("`a b`", "`a  b`", false),
        ] {
            assert_eq!(reads_alike(text, other), expected, "{text:?}, {other:?}");
        }
    }
}
