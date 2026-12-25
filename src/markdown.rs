//! Finds the links in a Markdown file, and the parts of it that are code. Reads
//! Markdown as GitHub does.

use std::ops::Range;

use pulldown_cmark::{Event, LinkType, Options, Parser, Tag, TagEnd};

use crate::frontmatter;

/// The parts of a Markdown file that matter here. Every place counts bytes from
/// the start of the file.
#[derive(Default)]
pub struct Markdown {
    /// Links and images, in the order of their places. A bare address, such as
    /// `<me@example.com>`, is not here.
    pub links: Vec<Link>,
    headings: Vec<Range<usize>>,
    /// Code spans and blocks. These lists are in order and do not overlap.
    code: Vec<Range<usize>>,
    /// Whole links and definitions, and the text in them that readers see.
    linked: Vec<Range<usize>>,
    shown: Vec<Range<usize>>,
}

pub struct Link {
    /// Where it leads, without Markdown's own escapes.
    pub destination: String,
    /// Where to correct it: the start of the link, or of the definition that it
    /// refers to.
    pub place: usize,
    /// All of the link where it is used, with its text.
    pub range: Range<usize>,
}

impl Markdown {
    /// Reads all but the frontmatter, which is not Markdown.
    pub fn parse(text: &str) -> Self {
        let body = frontmatter::split(text).and_then(|document| document.body_start());
        let start = body.unwrap_or_else(|| {
            let without_mark = text.strip_prefix('\u{feff}').unwrap_or(text);
            text.len() - without_mark.len()
        });
        let place = |range: Range<usize>| start + range.start..start + range.end;
        let options =
            Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_FOOTNOTES;
        let mut found = Self::default();
        let mut events = Parser::new_ext(&text[start..], options).into_offset_iter();
        // How many links and images the text is in, and whether the innermost
        // shows only where it leads. Such a link holds only text.
        let mut depth = 0;
        let mut is_bare = false;
        while let Some((event, range)) = events.next() {
            match event {
                Event::Code(_) => found.code.push(place(range)),
                Event::Start(Tag::CodeBlock(_)) => found.code.push(place(range)),
                Event::Start(Tag::Heading { .. }) => found.headings.push(place(range)),
                Event::Start(
                    Tag::Link {
                        link_type,
                        dest_url,
                        id,
                        ..
                    }
                    | Tag::Image {
                        link_type,
                        dest_url,
                        id,
                        ..
                    },
                ) => {
                    let has_definition = matches!(
                        link_type,
                        LinkType::Reference | LinkType::Collapsed | LinkType::Shortcut
                    );
                    let definition = has_definition
                        .then(|| events.reference_definitions().get(&id))
                        .flatten();
                    let own = definition.map_or(range.start, |found| found.span.start);
                    let range = place(range);
                    if depth == 0 {
                        found.linked.push(range.clone());
                    }
                    depth += 1;
                    is_bare = matches!(link_type, LinkType::Autolink | LinkType::Email);
                    if !is_bare {
                        found.links.push(Link {
                            destination: dest_url.into_string(),
                            place: start + own,
                            range,
                        });
                    }
                }
                Event::End(TagEnd::Link | TagEnd::Image) => {
                    depth -= 1;
                    is_bare = false;
                }
                Event::Text(_) if depth > 0 && !is_bare => {
                    found.shown.push(place(range));
                }
                _ => {}
            }
        }
        let definitions = events.reference_definitions().iter();
        found
            .linked
            .extend(definitions.map(|(_, definition)| place(definition.span.clone())));
        found.linked.sort_by_key(|range| range.start);
        found.code.sort_by_key(|range| range.start);
        found.links.sort_by_key(|link| link.place);
        found
    }

    /// Whether a place is in a code span or block.
    pub fn is_code(&self, place: usize) -> bool {
        holds(&self.code, place)
    }

    /// Whether a place is in a heading, whatever else it is in.
    pub fn is_heading(&self, place: usize) -> bool {
        holds(&self.headings, place)
    }

    /// Whether a place is in a link but not in its text, so that it says where the
    /// link leads.
    pub fn is_destination(&self, place: usize) -> bool {
        holds(&self.linked, place) && !holds(&self.shown, place)
    }
}

/// Whether any of these holds a place. They must be in order and not overlap.
pub fn holds(ranges: &[Range<usize>], place: usize) -> bool {
    let after = ranges.partition_point(|range| range.start <= place);
    after > 0 && place < ranges[after - 1].end
}

#[cfg(test)]
mod tests {
    use super::*;

    fn links(text: &str) -> Vec<(String, usize)> {
        let links = Markdown::parse(text).links.into_iter();
        links.map(|link| (link.destination, link.place)).collect()
    }

    #[test]
    fn links_and_images_of_every_kind_are_found() {
        let text = "[a](1.md) ![b](<2 x.md> \"t\") [![c](3.png)](4.md)\n\n[d][ref] [ref][] [ref]\n\n\
                    [ref]: 5.md\n[unused]: 6.md\n";
        let definition = text.find("[ref]: 5").unwrap();
        let expected = [
            ("1.md", 0),
            ("2 x.md", 10),
            ("4.md", 29),
            ("3.png", 30),
            ("5.md", definition),
            ("5.md", definition),
            ("5.md", definition),
        ];
        assert_eq!(
            links(text),
            expected.map(|(to, place)| (to.to_owned(), place))
        );
    }

    /// Agents and package files write people like this.
    #[test]
    fn a_bare_address_in_a_link_is_not_another_link() {
        for text in [
            "[Name <me@example.com>](1.md)",
            "[<https://example.com/x>](1.md)",
            "[<me@example.com> x][r]\n\n[r]: 1.md",
        ] {
            let found: Vec<_> = links(text).into_iter().map(|(to, _)| to).collect();
            assert_eq!(found, ["1.md"], "{text:?}");
        }
        assert_eq!(links("[<xx:y> ![a](1.png)](2.md)").len(), 2);
    }

    #[test]
    fn what_only_looks_like_a_link_is_not_one() {
        for text in [
            "`[a](1.md)`",
            "```\n[a](1.md)\n```",
            "    [a](1.md)",
            "[a] (1.md)",
            r"\[a](1.md)",
            "[a][b] [c]",
            "<https://example.com/x> <me@example.com>",
            "x[^1]\n\n[^1]: See",
            "<!-- [a](1.md) -->",
            "- [ ] a\n- [x] b",
        ] {
            assert_eq!(links(text), [], "{text:?}");
        }
    }

    #[test]
    fn frontmatter_is_not_markdown() {
        for start in [
            "---\r\ntitle: '[a](1.md)'\r\n---\r\n",
            "\u{feff}---\nx: |\n    y\n---\n",
            "\u{feff}",
        ] {
            let found = links(&format!("{start}[b](2.md)"));
            assert_eq!(found, [("2.md".to_owned(), start.len())]);
        }
        // Without an end, it is only a rule.
        assert_eq!(links("---\n[b](2.md)"), [("2.md".to_owned(), 4)]);
    }

    #[test]
    fn places_in_code_and_destinations_are_known() {
        let text = "x `x` [x](x \"x\") [`x`](x) <xx:x>\n\n> ~~~\n> x\n> ~~~\n\n[r]\n\n[r]: x\n\n    x\n\n\
             [<xx:x> x](x)";
        let markdown = Markdown::parse(text);
        let kinds: String = text
            .match_indices('x')
            .map(|(place, _)| match markdown.is_code(place) {
                true => 'c',
                false if markdown.is_destination(place) => 'd',
                false => 't',
            })
            .collect();
        assert_eq!(kinds, "tctddcddddcdcdddtd");
    }
}
