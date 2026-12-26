//! Finds the IDs of records in text, such as `// See ADR-012`.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::Path;

use crate::config::BASELINE_FILE;
use crate::frontmatter;
use crate::markdown::{Link, Markdown, holds};
use crate::records::{FEWEST_DIGITS, Records};
use crate::repo::{FilePath, ReadError, Repo};
use crate::text::Lines;
use crate::tokens;

/// Finds citations of the records of a repository.
pub struct Citations<'r> {
    records: &'r Records,
    /// What an ID may start with.
    prefixes: &'r HashSet<String>,
}

/// An ID that a file mentions. The record may not exist.
#[derive(Debug, PartialEq)]
pub struct Citation {
    pub id: String,
    /// The first line that has it, counting from 1.
    pub line: usize,
    /// How many times the file has it.
    pub times: usize,
}

/// An ID that a text uses in any way, once for each place.
pub struct Use<'t> {
    pub id: &'t str,
    pub line: usize,
    /// Whether it would only be an example with backticks around it.
    pub can_be_code: bool,
}

impl<'r> Citations<'r> {
    pub fn new(records: &'r Records) -> Self {
        Self::with_prefixes(records, records.prefixes())
    }

    /// Finds citations of files that may not be records too, for a caller that must
    /// say if one could not be used.
    pub fn of_doubtful_too(records: &'r Records) -> Self {
        Self::with_prefixes(records, records.possible_prefixes())
    }

    /// Finds IDs with these prefixes, whether or not any record has them.
    pub fn with_prefixes(records: &'r Records, prefixes: &'r HashSet<String>) -> Self {
        Self { records, prefixes }
    }

    /// Reads one file, and finds the IDs that it cites. A binary file has none.
    pub fn in_file(&self, repo: &Repo, path: &FilePath) -> Result<Vec<Citation>, ReadError> {
        let (real, contents) = repo.locate_and_read(path)?;
        let path = repo.own_path(path, &real);
        Ok(if tokens::is_binary(&contents) {
            Vec::new()
        } else {
            self.in_text(path, &String::from_utf8_lossy(&contents))
        })
    }

    /// Finds the IDs that the text of a file cites, each once, in the order of
    /// their first lines. Code in Markdown cites nothing, and neither do the
    /// frontmatter of a record, its own ID and the names of records in the baseline.
    /// Nothing does in a file whose IDs the config says are only examples, for any
    /// method here, so give the path of the file itself if Git lists that.
    ///
    /// An ID without a record does not count if it says where a link leads, or is
    /// in a bare URL or the text of a link to the same ID. Then it means something
    /// elsewhere, or the link is what is broken.
    pub fn in_text(&self, path: &FilePath, text: &str) -> Vec<Citation> {
        if path.as_ref() == Path::new(BASELINE_FILE) {
            return Vec::new();
        }
        let mut lines = Lines::new(text);
        let mut known: HashMap<&str, usize> = HashMap::new();
        let mut found: Vec<Citation> = Vec::new();
        for (place, id) in self.cited(path, text, false) {
            let index = *known.entry(id).or_insert(found.len());
            if index == found.len() {
                found.push(Citation {
                    id: id.to_owned(),
                    line: lines.at(place),
                    times: 0,
                });
            }
            found[index].times += 1;
        }
        found
    }

    /// Every place in the text of a file that cites this ID, in order. Unlike for
    /// `in_text`, the frontmatter of a record counts, because `supersedes` is there and is
    /// never an example.
    ///
    /// A record does not cite its own ID, unless `counts_own` says that the ID is no
    /// longer its own.
    pub fn places_of(&self, path: &FilePath, text: &str, id: &str, counts_own: bool) -> Vec<usize> {
        let own_ids = self.records.ids_in(path);
        let is_own = own_ids.is_some_and(|own| own.iter().any(|own| own == id));
        if is_own && !counts_own {
            return Vec::new();
        }
        let start = own_ids.map_or(0, |_| body_start(text));
        let places = self.ids(&text[..start], 0);
        let places = places.chain(self.cited(path, text, counts_own));
        let places = places.filter(|&(_, own)| own == id);
        places.map(|(place, _)| place).collect()
    }

    /// Every ID that a text uses in any way, so that none of them is given to a new
    /// record. Unlike for `in_text`, this includes the frontmatter
    /// and own ID of a record, links to files, and code in a heading, which a log may
    /// have for each entry. Other code and web addresses do not count. Where IDs are only
    /// examples, just the frontmatter of a record counts.
    pub fn in_use<'t>(&self, path: &FilePath, text: &'t str) -> Vec<Use<'t>> {
        let mut ids = self.ids(text, 0).peekable();
        if ids.peek().is_none() {
            return Vec::new();
        }
        let start = body_start(text);
        let end = match self.records.ids_in(path) {
            _ if !self.records.ignores_ids_in(path) => text.len(),
            Some(_) => start,
            None => 0,
        };
        let is_markdown = path.is_markdown() && end > 0;
        let markdown = is_markdown.then(|| Markdown::parse(text));
        let links = markdown.as_ref().map_or(&[][..], |own| &own.links);
        let linked = self.in_links(links, |link, _| link.destination.contains("://"));
        let mut words = Words::new(text);
        let mut urls = Urls::new(text);
        let mut lines = Lines::new(text);
        let mut found = Vec::new();
        for (place, id) in ids.take_while(|&(place, _)| place < end) {
            let can_be_code = markdown.as_ref().is_some_and(|markdown| {
                place >= start && !markdown.is_heading(place) && !markdown.is_destination(place)
            });
            let is_code = markdown.as_ref().is_some_and(|markdown| {
                (markdown.is_code(place) || words.is_in_backticks(place, markdown))
                    && !markdown.is_heading(place)
            });
            let is_elsewhere =
                linked.get(id).is_some_and(|links| holds(links, place)) || urls.hold(place);
            if !is_code && !is_elsewhere {
                found.push(Use {
                    id,
                    line: lines.at(place),
                    can_be_code,
                });
            }
        }
        found
    }

    /// Every citation in a text, as `in_text` describes them, with its place.
    fn cited<'t>(&self, path: &FilePath, text: &'t str, counts_own: bool) -> Vec<(usize, &'t str)> {
        let own_ids = self.records.ids_in(path);
        let start = own_ids.map_or(0, |_| body_start(text));
        let mut ids = self.ids(text, start).peekable();
        // The rest is slow, and most files cite nothing.
        if ids.peek().is_none() || self.records.ignores_ids_in(path) {
            return Vec::new();
        }
        let is_markdown = path.is_markdown();
        let markdown = is_markdown.then(|| Markdown::parse(text));
        let links = markdown.as_ref().map_or(&[][..], |own| &own.links);
        let linked = self.in_links(links, |_, id| !self.records.exists(id));
        let mut words = Words::new(text);
        let mut urls = Urls::new(text);
        let mut found = Vec::new();
        for (place, id) in ids {
            let is_own = !counts_own && own_ids.is_some_and(|own| own.iter().any(|own| own == id));
            let is_code = markdown.as_ref().is_some_and(|markdown| {
                markdown.is_code(place) || words.is_in_backticks(place, markdown)
            });
            if is_own || is_code {
                continue;
            }
            let mut leads_elsewhere = || {
                let markdown = markdown.as_ref();
                markdown.is_some_and(|markdown| markdown.is_destination(place))
                    || linked.get(id).is_some_and(|links| holds(links, place))
                    || urls.hold(place)
            };
            if !self.records.exists(id) && leads_elsewhere() {
                continue;
            }
            found.push((place, id));
        }
        found
    }

    /// The IDs in where these links lead, if they count, each with those links. The
    /// links of one ID are in order and do not overlap.
    fn in_links<'l>(
        &self,
        links: &'l [Link],
        counts: impl Fn(&Link, &str) -> bool,
    ) -> HashMap<&'l str, Vec<Range<usize>>> {
        let mut links: Vec<_> = links.iter().collect();
        links.sort_by_key(|link| link.range.start);
        let mut found: HashMap<&str, Vec<Range<usize>>> = HashMap::new();
        for link in links {
            for (_, id) in self.ids(&link.destination, 0) {
                if !counts(link, id) {
                    continue;
                }
                let own = found.entry(id).or_default();
                // One in the last is inside all of it, as an image in a link is.
                if own.last().is_none_or(|last| last.end <= link.range.start) {
                    own.push(link.range.clone());
                }
            }
        }
        found
    }

    /// Every ID from a place on, with its place, if a record has its prefix.
    fn ids<'t>(&self, text: &'t str, start: usize) -> impl Iterator<Item = (usize, &'t str)> {
        ids_in(&text[start..], self.prefixes).map(move |(place, id)| (start + place, id))
    }
}

/// Every ID in a text, with its place: one of these prefixes, a hyphen and three or
/// more digits, as a whole word.
pub fn ids_in<'t>(
    text: &'t str,
    prefixes: &HashSet<String>,
) -> impl Iterator<Item = (usize, &'t str)> {
    let longest_prefix = prefixes.iter().map(String::len).max().unwrap_or(0);
    text.match_indices('-').filter_map(move |(hyphen, _)| {
        let after = &text[hyphen + 1..];
        // This comes first, because it rules out nearly every hyphen.
        let digits = after.bytes().take_while(u8::is_ascii_digit).count();
        if digits < FEWEST_DIGITS || !ends_word(&after[digits..]) {
            return None;
        }
        let before = text.as_bytes()[..hyphen].iter().rev();
        let letters = before
            .take(longest_prefix + 1)
            .take_while(|byte| byte.is_ascii_alphanumeric())
            .count();
        let first = hyphen - letters;
        let is_known = prefixes.contains(&text[first..hyphen]);
        let previous = text[..first].chars().next_back();
        let is_start =
            !previous.is_some_and(|previous| previous.is_alphanumeric() || "-_".contains(previous));
        (is_known && is_start).then(|| (first, &text[first..hyphen + 1 + digits]))
    })
}

/// Where the text after the frontmatter starts, or the end if it never ends.
fn body_start(text: &str) -> usize {
    frontmatter::split(text).map_or(0, |document| document.body_start().unwrap_or(text.len()))
}

/// Finds out which words have backticks around them, going forward through a text
/// once. In a comment, HTML or frontmatter, backticks make no code, but they still
/// show that an ID, or the name of a file with one, is only an example.
struct Words<'t> {
    text: &'t str,
    /// The word at the last place asked about, up to white space or a backtick.
    last: Range<usize>,
}

impl<'t> Words<'t> {
    fn new(text: &'t str) -> Self {
        Self { text, last: 0..0 }
    }

    /// Whether the word at a place is in backticks. The place must be in a word, and
    /// not come before the last one.
    fn is_in_backticks(&mut self, place: usize, markdown: &Markdown) -> bool {
        // A long line may be one word with very many IDs.
        if place >= self.last.end {
            let is_end = |character: char| character.is_whitespace() || character == '`';
            let (before, after) = self.text.split_at(place);
            let length = before.chars().rev().take_while(|&own| !is_end(own));
            let start = place - length.map(char::len_utf8).sum::<usize>();
            let end = after.find(is_end).unwrap_or(after.len());
            self.last = start..place + end;
        }
        let Range { start, end } = self.last;
        self.text[..start].ends_with('`')
            && self.text[end..].starts_with('`')
            // Then it ends a code span, and the word is between two of them.
            && !markdown.is_code(start - 1)
    }
}

/// Finds out which places are in a bare URL, going forward through a text once.
struct Urls<'t> {
    text: &'t str,
    /// The first URL that ends after the last place asked about, from its `://`.
    /// It is empty and at the end if there are no more.
    next: Range<usize>,
}

impl<'t> Urls<'t> {
    fn new(text: &'t str) -> Self {
        Self { text, next: 0..0 }
    }

    /// Whether a URL holds a place, which must not come before the last one.
    fn hold(&mut self, place: usize) -> bool {
        while self.next.end <= place {
            let from = self.next.end;
            let mut slashes = self.text[from..].match_indices("://");
            let is_url = |&(offset, _): &(usize, &str)| {
                let scheme = self.text[..from + offset].bytes().next_back();
                scheme.is_some_and(|last| last.is_ascii_alphanumeric())
            };
            self.next = match slashes.find(is_url) {
                Some((offset, _)) => {
                    let start = from + offset;
                    start..start + url_length(&self.text[start..])
                }
                None => self.text.len()..usize::MAX,
            };
        }
        self.next.contains(&place)
    }
}

/// How long a URL is that goes on with this text, from its `://`. It ends at white
/// space, at a character that no URL has, or at a bracket that it did not open.
fn url_length(text: &str) -> usize {
    let mut open = 0_usize;
    let end = text.find(|character: char| {
        match character {
            '(' | '[' | '{' => open += 1,
            ')' | ']' | '}' if open == 0 => return true,
            ')' | ']' | '}' => open -= 1,
            _ => {}
        }
        character.is_whitespace() || character.is_control() || "\"'`<>|\\".contains(character)
    });
    end.unwrap_or(text.len())
}

/// Whether an ID can end before this text. It can in `ADR-012-keep-sessions.md`, but
/// not in `B-737-800`.
fn ends_word(after: &str) -> bool {
    let mut after = after.chars();
    match after.next() {
        Some('-') => !after.next().is_some_and(char::is_numeric),
        Some(next) => !(next.is_alphanumeric() || next == '_'),
        None => true,
    }
}

#[cfg(test)]
mod tests;
