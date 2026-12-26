//! Writes the logs of this repository again from its records, and compares those with what
//! became of them after an import. The unit tests in `src/logs.rs` use this file too.

use std::cmp::Reverse;
use std::fs;
use std::ops::Range;
use std::path::Path;

use pulldown_cmark::{Event, LinkType, Options, Parser, Tag};

/// The folders of records in `docs`. The log of each was next to it.
pub const FOLDERS: [&str; 3] = ["decisions", "bugs", EDGE_CASES];
/// The log of these was a list below topics, which give no status.
pub const EDGE_CASES: &str = "edge-cases";

/// What a log can say of a record. `paths` and other fields are only in the record.
pub struct Record {
    pub id: String,
    pub title: String,
    pub status: String,
    pub date: Option<String>,
    /// Without blank lines around it. Its relative links start at the top of the repository.
    pub text: String,
}

/// Reads the records in a folder of `docs`, given the top of the repository.
pub fn records(top: &Path, folder: &str) -> Vec<Record> {
    let files = fs::read_dir(top.join("docs").join(folder)).unwrap();
    let records = files.filter_map(|file| {
        let file = file.unwrap();
        let contents = fs::read_to_string(file.path()).unwrap();
        let (fields, text) = contents.strip_prefix("---\n")?.split_once("\n---\n")?;
        let field = |name: &str| {
            let mut lines = fields.lines();
            let value = lines.find_map(|own| own.strip_prefix(name)?.strip_prefix(':'))?;
            // It may be in quotation marks.
            let mut events = saphyr_parser::Parser::new_from_str(value);
            events.find_map(|event| match event.unwrap().0 {
                saphyr_parser::Event::Scalar(text, ..) => Some(text.into_owned()),
                _ => None,
            })
        };
        let path = format!("docs/{folder}/{}", file.file_name().to_str().unwrap());
        Some(Record {
            id: field("id")?,
            title: field("title").unwrap(),
            status: field("status").unwrap(),
            date: field("date"),
            text: with_links(text.trim_matches('\n'), |own| from_the_top(own, &path)),
        })
    });
    let mut records: Vec<_> = records.collect();
    assert!(!records.is_empty(), "there are no records in {folder}");
    records.sort_by(|a, b| a.id.cmp(&b.id));
    records
}

/// Writes the log of a folder, as a file in `docs`.
pub fn log(folder: &str, records: &[Record]) -> String {
    let mut log = format!("# The {folder}\n\nThis line is in no record.\n");
    if folder == EDGE_CASES {
        for (number, topic) in records.chunks(20).enumerate() {
            log += &format!("\n## Topic {number}\n\n");
            topic.iter().for_each(|own| log += &item(own));
        }
        return log;
    }
    let mut statuses: Vec<_> = records.iter().map(|own| own.status.as_str()).collect();
    statuses.sort_unstable();
    statuses.dedup();
    for status in statuses {
        let is_closed = (folder, status) == ("decisions", "accepted");
        let heading = if is_closed { "closed" } else { status };
        let (first, rest) = heading.split_at(1);
        log += &format!("\n## {}{rest}\n", first.to_uppercase());
        for own in records.iter().filter(|own| own.status == status) {
            let text = text_in_log(own);
            log += &format!("\n### {}. {}\n\n{text}\n", own.id, own.title);
        }
    }
    log
}

/// A record as an item of a list, with its text on the same line if it starts as a sentence
/// does, or goes on with that of the title. A list or a block of code needs its own lines.
fn item(own: &Record) -> String {
    let (id, title, text) = (&own.id, &own.title, text_in_log(own));
    let start = match text.chars().next() {
        Some('`') if text.starts_with("```") => format!("- **{id}. {title}.**\n\n"),
        Some(own) if own.is_lowercase() => format!("- **{id}. {title}**, "),
        Some(own) if own.is_alphabetic() || "`(".contains(own) => format!("- **{id}. {title}.** "),
        _ => format!("- **{id}. {title}.**\n\n"),
    };
    let mut item = String::new();
    for line in (start + &text).lines() {
        // What is not indented would end the item.
        let is_as_it_is = item.is_empty() || line.is_empty();
        let indent = if is_as_it_is { "" } else { "  " };
        item += &format!("{indent}{line}\n");
    }
    item
}

/// The text of a record in a log, where the links start in `docs`.
fn text_in_log(own: &Record) -> String {
    with_links(&with_deeper_headings(&own.text), |link| {
        let inside = link.strip_prefix("docs/").map(str::to_owned);
        is_relative(link).then(|| inside.unwrap_or_else(|| format!("../{link}")))
    })
}

/// Asserts that an import gave each record back. This is the status for those edge cases
/// whose log gives none.
#[track_caller]
pub fn assert_same(folder: &str, before: &[Record], after: &[Record], given: &str) {
    let ids = |all: &[Record]| all.iter().map(|own| own.id.clone()).collect::<Vec<_>>();
    let hint = "see docs/decisions/D-046*.md for what such a log cannot hold";
    assert_eq!(ids(after), ids(before), "{hint}");
    for (before, after) in before.iter().zip(after) {
        let hint = format!("{}: {hint}", before.id);
        // A log may have these after any title, so an import leaves them out.
        let title = |own: &Record| own.title.trim_end_matches(['.', ':']).to_owned();
        assert_eq!(title(after), title(before), "{hint}");
        assert_eq!(after.text, with_deeper_headings(&before.text), "{hint}");
        let is_given = folder == EDGE_CASES;
        let status = if is_given { given } else { &before.status };
        assert_eq!(after.status, status, "{hint}");
        if before.date.is_none() || has_date_in_text(before) {
            assert_eq!(after.date, before.date, "{hint}");
        }
    }
}

/// Whether the text says the date of a record as those here do, before any heading.
/// Otherwise it is only in the frontmatter, so a log has none.
pub fn has_date_in_text(own: &Record) -> bool {
    let lines = own.text.lines().take_while(|line| !line.starts_with('#'));
    let mut lines = lines.filter(|line| line.starts_with("- **Decided by**: "));
    let (Some(date), Some(line), None) = (&own.date, lines.next(), lines.next()) else {
        return false;
    };
    line.trim_end_matches('.').ends_with(&format!(", {date}"))
}

/// Moves headings below that of the entry, which a heading of the same level would end.
fn with_deeper_headings(text: &str) -> String {
    let events = Parser::new_ext(text, options()).into_offset_iter();
    let headings = events.filter(|(event, _)| matches!(event, Event::Start(Tag::Heading { .. })));
    let marks = headings.map(|(_, range)| (range.start..range.start, "###".to_owned()));
    replace(text, marks.collect())
}

/// Changes where links lead, but for those for which there is nothing. What only looks like
/// a link, such as one in code, stays.
fn with_links(text: &str, change: impl Fn(&str) -> Option<String>) -> String {
    let parser = Parser::new_ext(text, options());
    let mut links = Vec::new();
    for (_, own) in parser.reference_definitions().iter() {
        let label = text[own.span.clone()].find("]:").unwrap_or_default();
        links.push((own.dest.to_string(), own.span.start + label..own.span.end));
    }
    let events: Vec<_> = parser.into_offset_iter().collect();
    for (index, (event, range)) in events.iter().enumerate() {
        if let Event::Start(
            Tag::Link {
                link_type: LinkType::Inline,
                dest_url,
                ..
            }
            | Tag::Image {
                link_type: LinkType::Inline,
                dest_url,
                ..
            },
        ) = event
        {
            // The end of the link has the same range as its start.
            let inside = events[index + 1..].iter().take_while(|own| own.1 != *range);
            let start = inside.last().map_or(range.start, |own| own.1.end);
            links.push((dest_url.to_string(), start..range.end));
        }
    }
    // Each range starts after the text of the link, because that may repeat the path, and so
    // may the title behind it.
    let edits = links.into_iter().filter_map(|(old, range)| {
        let new = change(&old)?;
        let start = range.start + text[range].find(&old)?;
        Some((start..start + old.len(), new))
    });
    replace(text, edits.collect())
}

fn replace(text: &str, mut edits: Vec<(Range<usize>, String)>) -> String {
    let mut text = text.to_owned();
    edits.sort_by_key(|(range, _)| Reverse(range.start));
    for (range, new) in edits {
        text.replace_range(range, &new);
    }
    text
}

/// Where a relative link in a file leads, given the path of the file.
fn from_the_top(link: &str, file: &str) -> Option<String> {
    if !is_relative(link) {
        return None;
    }
    let (path, heading) = link.split_at(link.find('#').unwrap_or(link.len()));
    if path.is_empty() {
        return Some(format!("{file}{heading}"));
    }
    let mut parts: Vec<_> = file.split('/').collect();
    parts.pop();
    for part in path.split('/') {
        match part {
            "." => {}
            ".." => drop(parts.pop()),
            _ => parts.push(part),
        }
    }
    Some(parts.join("/") + heading)
}

fn is_relative(link: &str) -> bool {
    let start = link.split(['/', '#']).next().unwrap_or_default();
    !link.is_empty() && !link.starts_with('/') && !start.contains(':')
}

fn options() -> Options {
    Options::ENABLE_TABLES | Options::ENABLE_FOOTNOTES
}
