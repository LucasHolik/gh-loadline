//! Finds the links in a Markdown file, the parts of it that are code, and where its
//! headings and list items are. Reads Markdown as GitHub does.

mod anchors;
mod blocks;

use std::collections::HashMap;
use std::ops::Range;

use pulldown_cmark::{
    BrokenLink, BrokenLinkCallback, CodeBlockKind, Event, LinkType, OffsetIter, Options, Parser,
    Tag, TagEnd,
};

use crate::frontmatter;
use anchors::Anchors;
pub use blocks::{Blocks, Kind, reads_alike};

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
        let start = start_of_markdown(text);
        let place = |range: Range<usize>| start + range.start..start + range.end;
        let mut found = Self::default();
        let mut events = Parser::new_ext(&text[start..], options()).into_offset_iter();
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

/// Every link and image in a text, with the place in the text that says where it leads,
/// for whoever changes that. A bare address, such as `<me@example.com>`, is not here.
#[derive(Default)]
pub struct Links {
    /// In the order of their places.
    pub uses: Vec<Use>,
    /// What the text has of these, in order. Without any that comes after another with
    /// the same label, because it has no effect.
    pub definitions: Vec<Definition>,
    /// Where a footnote is referred to, with its label.
    pub footnotes: Vec<(String, usize)>,
    /// Where each label of a footnote is defined.
    pub footnote_places: HashMap<String, usize>,
    /// Pieces of HTML, in which a link is not Markdown.
    pub html: Vec<Range<usize>>,
    /// Where each heading starts, in order, with the name that links to it have on GitHub,
    /// such as `context-1`. Without headings in HTML, and without those whose name cannot be
    /// told, or may lead to something else that comes first.
    pub headings: Vec<(usize, String)>,
}

/// A link or an image.
pub struct Use {
    /// All of it, with its text.
    pub range: Range<usize>,
    pub is_image: bool,
    /// Where it leads, without Markdown's own escapes.
    pub destination: String,
    pub title: String,
    pub source: Source,
}

/// What says where a link leads.
pub enum Source {
    /// The link itself, at this place, if that could be found.
    Inline(Option<Range<usize>>),
    /// The definition in this text that starts at this place, with the label that the
    /// link has.
    Here(String, usize),
    /// A definition with this label in the text that this one is a part of.
    Elsewhere(String),
}

/// What says where all links with a label lead, as in `[label]: a.md "title"`.
pub struct Definition {
    pub label: String,
    pub destination: String,
    pub title: String,
    /// All of it.
    pub range: Range<usize>,
    /// The destination as it is written, without angle brackets, if it could be found.
    pub place: Option<Range<usize>>,
}

/// Finds what defines a label in a text.
pub struct Definitions<'t> {
    text: &'t str,
    start: usize,
    // Its map alone knows which labels are the same.
    parser: OffsetIter<'t>,
}

impl<'t> Definitions<'t> {
    /// Reads all but the frontmatter.
    pub fn of(text: &'t str) -> Self {
        let start = start_of_markdown(text);
        let parser = Parser::new_ext(&text[start..], options()).into_offset_iter();
        Self {
            text,
            start,
            parser,
        }
    }

    pub fn get(&self, label: &str) -> Option<Definition> {
        let found = self.parser.reference_definitions().get(label)?;
        let start = self.start;
        let range = start + found.span.start..start + found.span.end;
        let title = found.title.as_deref();
        Some(Definition::new(self.text, range, label, &found.dest, title))
    }
}

impl Links {
    /// Reads all but the frontmatter.
    pub fn of(text: &str) -> Self {
        let start = start_of_markdown(text);
        let parser = Parser::new_ext(&text[start..], options());
        Self::read(text, start, parser.into_offset_iter())
    }

    /// Reads a text without frontmatter that is a part of another, in which there may be
    /// more definitions.
    pub fn of_part(text: &str, whole: Option<&Definitions>) -> Self {
        let find = |link: BrokenLink| {
            let found = whole?.get(&link.reference)?;
            Some((found.destination.into(), found.title.into()))
        };
        let parser = Parser::new_with_broken_link_callback(text, options(), Some(find));
        Self::read(text, 0, parser.into_offset_iter())
    }

    fn read<'t, F: BrokenLinkCallback<'t>>(
        text: &str,
        start: usize,
        mut events: OffsetIter<'t, F>,
    ) -> Self {
        let mut found = Self::default();
        // The position of each link that is open, unless it is a bare address, and where
        // the last thing in it ends.
        let mut open: Vec<(Option<usize>, usize)> = Vec::new();
        let mut anchors = Anchors::default();
        // The text of the heading that is being read, and how many images it is in, whose
        // text does not count.
        let mut heading: Option<String> = None;
        let mut images = 0;
        while let Some((event, range)) = events.next() {
            let range = start + range.start..start + range.end;
            if let Event::End(TagEnd::Link | TagEnd::Image) = &event {
                let (position, end) = open.pop().unwrap_or_default();
                if let Some(own) = position.map(|own| &mut found.uses[own])
                    && let Source::Inline(place) = &mut own.source
                {
                    *place = inline_place(text, end..own.range.end, &own.destination);
                }
            }
            if let Some((_, end)) = open.last_mut() {
                *end = range.end.max(*end);
            }
            let is_image = matches!(event, Event::Start(Tag::Image { .. }));
            match &event {
                Event::Start(Tag::Heading { .. }) => heading = Some(String::new()),
                Event::End(TagEnd::Heading(_)) => {
                    let name = anchors.name(&heading.take().unwrap_or_default());
                    found.headings.push((range.start, name));
                }
                Event::Start(Tag::Image { .. }) => images += 1,
                Event::End(TagEnd::Image) => images -= 1,
                Event::Text(own) | Event::Code(own) if images == 0 => {
                    heading.iter_mut().for_each(|text| text.push_str(own));
                }
                _ => {}
            }
            match event {
                Event::Html(_) | Event::InlineHtml(_) => found.html.push(range),
                Event::FootnoteReference(label) => {
                    found.footnotes.push((label.to_lowercase(), range.start));
                }
                Event::Start(Tag::FootnoteDefinition(label)) => {
                    let label = label.to_lowercase();
                    found.footnote_places.entry(label).or_insert(range.start);
                }
                Event::Start(
                    Tag::Link {
                        link_type,
                        dest_url,
                        title,
                        id,
                    }
                    | Tag::Image {
                        link_type,
                        dest_url,
                        title,
                        id,
                    },
                ) => {
                    let source = match link_type {
                        LinkType::Autolink | LinkType::Email => None,
                        LinkType::Inline | LinkType::WikiLink { .. } => Some(Source::Inline(None)),
                        _ => {
                            let own = events.reference_definitions().get(&id);
                            let place = own.map(|own| start + own.span.start);
                            Some(match place {
                                Some(place) => Source::Here(id.into_string(), place),
                                None => Source::Elsewhere(id.into_string()),
                            })
                        }
                    };
                    open.push((source.is_some().then_some(found.uses.len()), range.start));
                    found.uses.extend(source.map(|source| Use {
                        range,
                        is_image,
                        destination: dest_url.into_string(),
                        title: title.into_string(),
                        source,
                    }));
                }
                _ => {}
            }
        }
        let html = found.html.iter().map(|own| &text[own.clone()]);
        anchors.read_html(&html.collect::<String>());
        found.headings.retain(|(_, name)| anchors.is_certain(name));
        let definitions = events.reference_definitions().iter();
        found.definitions = definitions
            .map(|(label, own)| {
                let range = start + own.span.start..start + own.span.end;
                Definition::new(text, range, label, &own.dest, own.title.as_deref())
            })
            .collect();
        found.definitions.sort_by_key(|own| own.range.start);
        found
    }
}

impl Definition {
    fn new(
        text: &str,
        range: Range<usize>,
        label: &str,
        destination: &str,
        title: Option<&str>,
    ) -> Self {
        let own = &text[range.clone()];
        // The label may have brackets with a backslash before them.
        let mut is_escaped = false;
        let end = own.find(|letter| {
            let is_end = letter == ']' && !is_escaped;
            is_escaped = letter == '\\' && !is_escaped;
            is_end
        });
        let place = end
            .filter(|&end| own[end..].starts_with("]:"))
            .and_then(|end| destination_at(text, range.start + end + 2..range.end))
            .filter(|place| may_be(&text[place.clone()], destination));
        Self {
            label: label.to_owned(),
            destination: destination.to_owned(),
            title: title.unwrap_or_default().to_owned(),
            range,
            place,
        }
    }
}

/// Finds the destination in the end of a link, after its text.
fn inline_place(text: &str, end: Range<usize>, destination: &str) -> Option<Range<usize>> {
    let marks = text[end.clone()].match_indices("](");
    let mut places = marks.filter_map(|(mark, _)| {
        let place = destination_at(text, end.start + mark + 2..end.end)?;
        let rest = text[place.end..end.end].trim_start_matches('>');
        let is_all = rest.starts_with(|own: char| own == ')' || own.is_ascii_whitespace());
        (is_all && may_be(&text[place.clone()], destination)).then_some(place)
    });
    places.next()
}

/// Whether this may be how a destination is written. With Markdown's own escapes, only
/// reading it can tell.
fn may_be(written: &str, destination: &str) -> bool {
    written == destination || written.contains(['\\', '&'])
}

/// The place of the destination that comes first in a range, without angle brackets.
fn destination_at(text: &str, range: Range<usize>) -> Option<Range<usize>> {
    let own = &text[range.clone()];
    let mut start = own.len() - own.trim_ascii_start().len();
    if own[..start].contains(['\n', '\r']) {
        // In a quote, the next line starts with its mark.
        let is_mark = |letter: char| letter == '>' || letter.is_ascii_whitespace();
        start = own.len() - own.trim_start_matches(is_mark).len();
    }
    let is_in_brackets = own[start..].starts_with('<');
    start += usize::from(is_in_brackets);
    let mut depth = 0;
    let mut is_escaped = false;
    let end = own[start..].find(|letter: char| {
        if std::mem::take(&mut is_escaped) && letter.is_ascii_punctuation() {
            return false;
        }
        match letter {
            '\\' => is_escaped = true,
            '>' if is_in_brackets => return true,
            _ if is_in_brackets => {}
            '(' => depth += 1,
            ')' if depth == 0 => return true,
            ')' => depth -= 1,
            _ => return letter <= ' ',
        }
        false
    });
    let end = match end {
        None if is_in_brackets => return None,
        end => end.unwrap_or(own.len() - start),
    };
    Some(range.start + start..range.start + start + end)
}

/// The values of the attributes with these names in a piece of HTML, such as `a.png` for
/// `src="a.png"` and `src=a.png`. Also those whose names only end like these.
pub fn values_in_html<'h>(html: &'h str, names: &[&str]) -> impl Iterator<Item = &'h str> {
    let mut parts = html.split('=').peekable();
    std::iter::from_fn(move || {
        loop {
            let before = parts.next()?.trim_ascii_end().as_bytes();
            let after = parts.peek()?.trim_ascii_start();
            let is_meant = names.iter().any(|name| {
                let start = before.len().saturating_sub(name.len());
                before[start..].eq_ignore_ascii_case(name.as_bytes())
            });
            if is_meant {
                // It may go on after another `=`, but that is enough to name it.
                let own = match after.chars().next() {
                    Some(quote @ ('"' | '\'')) => after[1..].split(quote).next(),
                    _ => after
                        .split(|own: char| own == '>' || own.is_whitespace())
                        .next(),
                };
                return Some(own.unwrap_or_default());
            }
        }
    })
}

/// Where something starts before this place that goes on after it, such as a code block or
/// an HTML comment that nobody closed. Nothing if what follows reads as if it stood alone.
pub fn cut_through(text: &str, place: usize) -> Option<usize> {
    let start = start_of_markdown(text);
    if place < start && !text[..place].trim_start_matches('\u{feff}').is_empty() {
        return Some(0);
    }
    let mut depth = 0;
    let events = Parser::new_ext(&text[start..], options()).into_offset_iter();
    for (event, range) in events {
        let own = start + range.start..start + range.end;
        let is_outermost = depth == 0;
        match event {
            Event::Start(_) => depth += 1,
            Event::End(_) => depth -= 1,
            _ => {}
        }
        if is_outermost && own.start < place && place < own.end {
            return Some(own.start);
        }
    }
    None
}

fn options() -> Options {
    Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_FOOTNOTES
}

/// Where the Markdown starts, after any frontmatter or byte order mark.
fn start_of_markdown(text: &str) -> usize {
    let body = frontmatter::split(text).and_then(|document| document.body_start());
    body.unwrap_or_else(|| {
        let without_mark = text.strip_prefix('\u{feff}').unwrap_or(text);
        text.len() - without_mark.len()
    })
}

/// How a Markdown file is divided: its headings, rules and list items, in the order
/// of their places, which count bytes from the start of the file. What is in a quote
/// or a footnote is left out, and so are headings and rules in a list.
#[derive(Default)]
pub struct Outline {
    pub blocks: Vec<Block>,
    /// Code blocks between fences, in order.
    fenced: Vec<Range<usize>>,
    /// What has a syntax of its own, in order: tables, quotes, code and HTML. The
    /// words say where something in it is. What is inside another is left out.
    set_apart: Vec<(Range<usize>, &'static str)>,
    /// Code and comments, in order, wherever they are.
    unread: Vec<Range<usize>>,
}

pub struct Block {
    pub kind: BlockKind,
    /// All of it, with its marks. For an item, that includes the lists in it.
    pub range: Range<usize>,
    /// The text of a heading, or the paragraph that an item starts with, without the
    /// marks before and after it. An item that starts with anything else is left out.
    pub text: Range<usize>,
    /// The parts of the text that have marks around them, in order. One that holds
    /// another comes before it.
    pub spans: Vec<Span>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BlockKind {
    /// With its level, from 1 to 6.
    Heading(u8),
    Item,
    /// A line across the page, such as `---`, which has no text.
    Rule,
}

pub struct Span {
    pub kind: SpanKind,
    pub range: Range<usize>,
    /// The same without its marks.
    pub inner: Range<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SpanKind {
    /// In bold or italics.
    Emphasis,
    Struck,
    Code,
    Link,
}

impl Outline {
    /// Reads all but the frontmatter.
    pub fn parse(text: &str) -> Self {
        let start = start_of_markdown(text);
        let mut found = Self::default();
        // The heading or item whose text is being read.
        let mut current: Option<Reading> = None;
        // How many items, and how many quotes and footnotes, are open.
        let (mut items, mut quotes) = (0, 0);
        let events = Parser::new_ext(&text[start..], options()).into_offset_iter();
        for (event, range) in events {
            let range = start + range.start..start + range.end;
            let place = match &event {
                Event::Start(Tag::Table(_)) => Some("in a table"),
                Event::Start(Tag::BlockQuote(_)) => Some("in a quote"),
                Event::Start(Tag::CodeBlock(_)) => Some("in code"),
                // A comment in a line of text may have lines of its own.
                Event::Start(Tag::HtmlBlock) | Event::InlineHtml(_) => {
                    let is_comment = text[range.clone()].trim_start().starts_with("<!--");
                    Some(if is_comment {
                        "in a comment"
                    } else {
                        "in HTML"
                    })
                }
                _ => None,
            };
            match (&event, place) {
                (Event::Code(_), _) | (_, Some("in code")) => found.unread.push(range.clone()),
                // Its last line may go on with text, and with other comments.
                (_, Some("in a comment")) => {
                    let mut end = range.start;
                    for part in text[range.clone()].split_inclusive("-->") {
                        let start = part.find("<!--").map(|own| end + own);
                        end += part.len();
                        found.unread.extend(start.map(|own| own..end));
                    }
                }
                _ => {}
            }
            let last = found.set_apart.last().map_or(0, |(own, _)| own.end);
            let place = place.filter(|_| range.start >= last);
            found
                .set_apart
                .extend(place.map(|place| (range.clone(), place)));
            // Only what can be in a line of text goes on with it.
            match &event {
                Event::Text(_)
                | Event::InlineHtml(_)
                | Event::FootnoteReference(_)
                | Event::SoftBreak
                | Event::HardBreak => {
                    if let Some(own) = &mut current {
                        own.add(text, &range);
                    }
                    continue;
                }
                Event::Code(_) => {
                    if let Some(own) = &mut current {
                        own.add(text, &range);
                        let inner = inside_backticks(text, &range);
                        let kind = SpanKind::Code;
                        own.block.spans.push(Span { kind, range, inner });
                    }
                    continue;
                }
                Event::Start(
                    tag @ (Tag::Emphasis
                    | Tag::Strong
                    | Tag::Strikethrough
                    | Tag::Link { .. }
                    | Tag::Image { .. }),
                ) => {
                    if let Some(own) = &mut current {
                        own.add(text, &range);
                        let kind = match tag {
                            Tag::Emphasis | Tag::Strong => Some(SpanKind::Emphasis),
                            Tag::Strikethrough => Some(SpanKind::Struck),
                            Tag::Link { .. } => Some(SpanKind::Link),
                            _ => None,
                        };
                        own.open.push(kind.map(|kind| {
                            let inner = range.end..range.end;
                            own.block.spans.push(Span { kind, range, inner });
                            own.block.spans.len() - 1
                        }));
                    }
                    continue;
                }
                Event::End(
                    TagEnd::Emphasis
                    | TagEnd::Strong
                    | TagEnd::Strikethrough
                    | TagEnd::Link
                    | TagEnd::Image,
                ) => {
                    if let Some(own) = &mut current {
                        own.open.pop();
                    }
                    continue;
                }
                // The text of an item in a list with blank lines.
                Event::Start(Tag::Paragraph)
                    if current
                        .as_ref()
                        .is_some_and(|own| own.block.text.is_empty()) =>
                {
                    continue;
                }
                _ => {}
            }
            let read = current.take().map(|own| own.block);
            // What a link leads to can be defined between the marker and the text.
            let starts_with_text = |own: &Block| {
                let before = &text[own.range.start..own.text.start];
                !own.text.is_empty() && before.split_ascii_whitespace().count() == 1
            };
            let is_item = |own: &Block| own.kind == BlockKind::Item;
            found
                .blocks
                .extend(read.filter(|own| !is_item(own) || starts_with_text(own)));
            match event {
                Event::Start(Tag::Item) => {
                    items += 1;
                    current = (quotes == 0).then(|| Reading::new(BlockKind::Item, range));
                }
                Event::End(TagEnd::Item) => items -= 1,
                Event::Start(Tag::BlockQuote(_) | Tag::FootnoteDefinition(_)) => quotes += 1,
                Event::End(TagEnd::BlockQuote(_) | TagEnd::FootnoteDefinition) => quotes -= 1,
                Event::Start(Tag::Heading { level, .. }) if items + quotes == 0 => {
                    current = Some(Reading::new(BlockKind::Heading(level as u8), range));
                }
                Event::Rule if items + quotes == 0 => {
                    found
                        .blocks
                        .push(Reading::new(BlockKind::Rule, range).block);
                }
                Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(_))) => found.fenced.push(range),
                _ => {}
            }
        }
        found
    }

    /// Whether a line that starts at this place is in a code block between fences,
    /// but does not start it.
    pub fn is_in_fences(&self, line_start: usize) -> bool {
        let before = self.fenced.partition_point(|own| own.start < line_start);
        before > 0 && line_start < self.fenced[before - 1].end
    }

    /// Whether a place is in code or in a comment, whatever else that is in.
    pub fn is_unread(&self, place: usize) -> bool {
        holds(&self.unread, place)
    }

    /// Where a place is, such as `in a table`, if it is in something with a syntax of
    /// its own.
    pub fn set_apart(&self, place: usize) -> Option<&'static str> {
        let after = self
            .set_apart
            .partition_point(|(own, _)| own.start <= place);
        let (range, words) = self.set_apart[..after].last()?;
        (place < range.end).then_some(*words)
    }
}

/// A block whose text is not complete.
struct Reading {
    block: Block,
    /// The positions of the spans that are open, or nothing for an image.
    open: Vec<Option<usize>>,
}

impl Reading {
    fn new(kind: BlockKind, range: Range<usize>) -> Self {
        Self {
            block: Block {
                kind,
                text: range.start..range.start,
                range,
                spans: Vec::new(),
            },
            open: Vec::new(),
        }
    }

    /// Adds a part of the text, which is also part of the innermost open span.
    fn add(&mut self, text: &str, range: &Range<usize>) {
        // The parser leaves out the backslash before a character.
        let is_escaped = text[..range.start].ends_with('\\');
        let start = range.start - usize::from(is_escaped);
        let block = &mut self.block;
        let parent = self.open.last().copied().flatten();
        let inner = parent.map(|own| &mut block.spans[own].inner);
        for whole in [Some(&mut block.text), inner].into_iter().flatten() {
            if whole.start == whole.end {
                *whole = start..start;
            }
            // The parts of a span come after all of it.
            whole.end = whole.end.max(range.end);
        }
    }
}

/// What a code span has between its backticks, without the space that may be next to
/// them on both sides.
fn inside_backticks(text: &str, range: &Range<usize>) -> Range<usize> {
    let own = &text[range.clone()];
    let marks = own.len() - own.trim_start_matches('`').len();
    let (start, end) = (range.start + marks, range.end - marks);
    let inner = &text[start..end];
    let has_spaces = inner.len() > 2 && inner.starts_with(' ') && inner.ends_with(' ');
    let space = usize::from(has_spaces);
    start + space..end - space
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

    /// Every block as its kind, its text and what is inside its marks.
    fn outline(text: &str) -> Vec<(BlockKind, &str, Vec<&str>)> {
        let blocks = Outline::parse(text).blocks.into_iter();
        blocks
            .map(|own| {
                let inner = own.spans.iter().map(|span| &text[span.inner.clone()]);
                (own.kind, &text[own.text.clone()], inner.collect())
            })
            .collect()
    }

    #[test]
    fn headings_items_and_rules_are_found_with_their_text() {
        use BlockKind::{Heading, Item, Rule};
        let text = "\u{feff}# *a* b #\n\nc\nd\n---\n\n***\n- **e `f`** g\n  h\n\n  i\n  - \\[j\n\n1. [k](l)\n\n##\n";
        let expected = [
            (Heading(1), "*a* b", vec!["a"]),
            (Heading(2), "c\nd", vec![]),
            (Rule, "", vec![]),
            (Item, "**e `f`** g\n  h", vec!["e `f`", "f"]),
            (Item, "\\[j", vec![]),
            (Item, "[k](l)", vec!["k"]),
            (Heading(2), "", vec![]),
        ];
        assert_eq!(outline(text), expected);
    }

    #[test]
    fn what_is_in_a_quote_or_code_is_in_no_outline() {
        for text in [
            "> # a\n> - b\n> ---",
            "```\n# a\n- b\n```",
            "- # a",
            "- ```\n  # a\n  ```",
            "- [a]: b\n  c",
            "-\n",
            "[^1]: a\n    - b\n",
            "---\na: b\n---\n",
            "<!--\n# a\n-->",
        ] {
            assert_eq!(outline(text), [], "{text:?}");
        }
    }
}
