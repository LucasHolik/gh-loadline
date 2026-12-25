//! Finds the IDs of records in text, such as `// See D-012`.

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
    longest_prefix: usize,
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
        let longest = prefixes.iter().map(String::len).max();
        Self {
            records,
            prefixes,
            longest_prefix: longest.unwrap_or(0),
        }
    }

    /// Reads one file, and finds the IDs that it cites. A binary file has none.
    pub fn in_file(&self, repo: &Repo, path: &FilePath) -> Result<Vec<Citation>, ReadError> {
        let (real, contents) = repo.locate_and_read(path)?;
        // Git may list only a symlink to it.
        let is_record = self.records.ids_in(&real).is_some();
        let path = if is_record { &real } else { path };
        Ok(if tokens::is_binary(&contents) {
            Vec::new()
        } else {
            self.in_text(path, &String::from_utf8_lossy(&contents))
        })
    }

    /// Finds the IDs that the text of a file cites, each once, in the order of
    /// their first lines. Code in Markdown cites nothing, and neither do the
    /// frontmatter of a record, its own ID and the names of records in the baseline.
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
    /// `in_text`, the frontmatter of a record counts, because `supersedes` is there.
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
    /// have for each entry. Other code and web addresses do not count.
    pub fn in_use<'t>(&self, path: &FilePath, text: &'t str) -> Vec<Use<'t>> {
        let mut ids = self.ids(text, 0).peekable();
        let is_markdown = path.is_markdown() && ids.peek().is_some();
        let markdown = is_markdown.then(|| Markdown::parse(text));
        let links = markdown.as_ref().map_or(&[][..], |own| &own.links);
        let linked = self.in_links(links, |link, _| link.destination.contains("://"));
        let start = body_start(text);
        let mut words = Words::new(text);
        let mut urls = Urls::new(text);
        let mut lines = Lines::new(text);
        let mut found = Vec::new();
        for (place, id) in ids {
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
        // Reading Markdown is slow, and most files cite nothing.
        let is_markdown = path.is_markdown() && ids.peek().is_some();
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

    /// Every ID from a place on, with its place: a prefix that a record has, a
    /// hyphen and three or more digits, as a whole word.
    fn ids<'t>(&self, text: &'t str, start: usize) -> impl Iterator<Item = (usize, &'t str)> {
        let hyphens = text[start..].match_indices('-');
        hyphens.filter_map(move |(offset, _)| {
            let hyphen = start + offset;
            let after = &text[hyphen + 1..];
            // This comes first, because it rules out nearly every hyphen.
            let digits = after.bytes().take_while(u8::is_ascii_digit).count();
            if digits < FEWEST_DIGITS || !ends_word(&after[digits..]) {
                return None;
            }
            let before = text.as_bytes()[start..hyphen].iter().rev();
            let letters = before
                .take(self.longest_prefix + 1)
                .take_while(|byte| byte.is_ascii_alphanumeric())
                .count();
            let first = hyphen - letters;
            let is_known = self.prefixes.contains(&text[first..hyphen]);
            let previous = text[start..first].chars().next_back();
            let is_start = !previous
                .is_some_and(|previous| previous.is_alphanumeric() || "-_".contains(previous));
            (is_known && is_start).then(|| (first, &text[first..hyphen + 1 + digits]))
        })
    }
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

/// Whether an ID can end before this text. It can in `D-012-keep-sessions.md`, but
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
mod tests {
    use super::*;
    use crate::config::Config;

    const DECISION: &str = "---\nid: D-012\ntitle: x\nstatus: open\npaths: [B-012]\n---\n";

    /// Calls this with the records of a repository that has one decision, one bug
    /// and these files.
    fn with_files<T>(files: &[(&str, &str)], work: impl FnOnce(&Repo, &Citations) -> T) -> T {
        let folder = tempfile::tempdir().unwrap();
        let bug = DECISION.replace("D-012", "B-0001").replace("B-012", "x");
        let own = [
            ("docs/decisions/D-012-x.md", DECISION),
            ("docs/bugs/B-0001.md", &bug),
        ];
        let files = [&own[..], files].concat();
        for (path, text) in &files {
            let path = folder.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let paths: Vec<_> = files.iter().map(|&(path, _)| path).collect();
        let repo = Repo::with_files(folder.path(), &paths);
        let config = Config::load(&repo).unwrap_or_else(|error| panic!("{error}"));
        let records = Records::load(&repo, &config);
        work(&repo, &Citations::new(&records))
    }

    /// What a file cites, as the ID, the line and how many times.
    fn cited(path: &str, text: &str) -> Vec<(String, usize, usize)> {
        with_files(&[(path, text)], |repo, citations| {
            let path = repo.files().iter().find(|own| own.exact() == path);
            let found = citations.in_file(repo, path.unwrap()).unwrap();
            let found = found.into_iter();
            found.map(|own| (own.id, own.line, own.times)).collect()
        })
    }

    fn ids(path: &str, text: &str) -> Vec<String> {
        let cited = cited(path, text).into_iter();
        cited.map(|(id, ..)| id).collect()
    }

    /// E-077.
    #[test]
    fn an_id_is_a_whole_word() {
        for text in [
            "D-012",
            "(D-012)",
            "\"D-012\"",
            "D-012.",
            "D-012,B",
            "see:D-012;",
            "D-012-",
            "D-012-keep-sessions.md",
            "D-012--x",
            "docs/decisions/D-012.md",
            "\u{2014}D-012\u{2014}",
            "D-012\r\n",
            "//D-012",
            "x D-012's",
            "日本。D-012。",
            "#D-012",
            "@D-012",
            "D-012/D-012",
        ] {
            assert_eq!(ids("a.rs", text), ["D-012"], "{text}");
        }
        for text in [
            "COVID-019",
            "RFD-0123",
            "éD-012",
            "1D-012",
            "_D-012",
            "-D-012",
            "x-D-012",
            "D-012x",
            "D-012é",
            "D-012_x",
            "D-012-800",
            "D-012-٣",
            "D-01",
            "D-٠١٢",
            "d-012",
            "D-",
            "-012",
            "D--012",
            "D 012",
            // No record has this prefix.
            "E-012",
        ] {
            assert_eq!(ids("a.rs", text), [""; 0], "{text}");
        }
        assert_eq!(ids("a.rs", "D-0012 B-737"), ["D-0012", "B-737"]);
    }

    #[test]
    fn each_id_is_given_once_with_its_first_line() {
        let found = cited("a.rs", "x\r\nD-001\nB-002 D-001\n\nD-001 D-003");
        let expected = [("D-001", 2, 3), ("B-002", 3, 1), ("D-003", 5, 1)];
        assert_eq!(
            found,
            expected.map(|(id, line, times)| (id.to_owned(), line, times))
        );
    }

    /// E-078.
    #[test]
    fn code_in_markdown_cites_nothing() {
        let text = "`D-001` D-002\n\n```\nD-003\n```\n\n    D-004\n\n~~~md\nD-005\n~~~\n\
                    <!-- D-006 -->\n\n| a |\n|-|\n| D-007 `D-008` |\n\n# D-009\n\nD-010[^1]\n\n\
                    [^1]: D-011\n";
        let shown = ["D-002", "D-006", "D-007", "D-009", "D-010", "D-011"];
        assert_eq!(ids("a.md", text), shown);
        assert_eq!(ids("a.txt", text).len(), 11);
        // This is not Markdown, although it may look like it.
        assert_eq!(ids("a.md", "---\nabout:\n    D-001\n---\n"), ["D-001"]);
    }

    #[test]
    fn where_a_link_leads_is_a_citation_only_of_a_record_that_exists() {
        let text = "[a](docs/D-012.md) [b](docs/D-001.md) [D-002](x) ![D-003](D-004.png) \
                    [c][r] <https://example.com/D-005> https://example.com/D-006\n\n[r]: D-007.md\n\n\
                    [unused]: D-008.md\n";
        let expected = ["D-012", "D-002", "D-003"];
        assert_eq!(ids("a.md", text), expected);
    }

    /// The link is what is broken, or it leads to the record of something else.
    #[test]
    fn a_missing_id_in_the_text_of_a_link_to_it_is_not_a_citation() {
        for text in [
            "[D-099](docs/D-099-x.md)",
            "[see **D-099**, x][r]\n\n[r]: https://example.com/D-099",
            "[D-099]\n\n[D-099]: x/D-099.md",
            "[D-099][b] [D-099][a]\n\n[a]: x/D-099.md\n[b]: D-099.md",
            "[![D-099](x.png)](D-099.md)",
            "[![D-099](D-099.png) D-099](D-099.md) ![D-099](D-099.md)",
        ] {
            assert_eq!(ids("a.md", text), [""; 0], "{text}");
        }
        for text in [
            "[D-099](D-098.md)",
            "[x](D-099.md) D-099",
            "[x](D-099.md) [D-099](x.md)",
            "[![x](D-099.png) D-099](x.md)",
            "[D-099](D-0990.md)",
        ] {
            assert_eq!(ids("a.md", text), ["D-099"], "{text}");
        }
        assert_eq!(ids("a.md", "[D-012](x/D-012.md)"), ["D-012"]);
    }

    #[test]
    fn a_missing_id_in_a_bare_url_is_not_a_citation() {
        for text in [
            "https://example.com/browse/D-099",
            "x (see https://example.com/D-099) x",
            "https://example.com/a_(b)/D-099",
            "\"ssh://example.com/D-099\"",
            "http://a http://b/D-099?x=D-098#D-097",
            "http://a/http://b/D-099",
        ] {
            assert_eq!(ids("a.rs", text), [""; 0], "{text}");
            assert_eq!(ids("a.md", text), [""; 0], "{text}");
        }
        for text in [
            "https://example.com D-099",
            "https://example.com\nD-099",
            "(https://example.com)D-099",
            "[https://example.com]D-099",
            "'https://example.com'D-099",
            "`https://example.com`D-099",
            "<https://example.com>D-099",
            "|https://example.com|D-099",
            "https://example.com\\D-099",
            "D-099 https://example.com",
            "D-099://example.com",
            "://D-099",
            " ://D-099",
            " ://a://b D-099",
            "//example.com/D-099",
        ] {
            assert_eq!(ids("a.rs", text), ["D-099"], "{text}");
        }
        // One that has a record still counts.
        for path in ["a.rs", "a.md"] {
            assert_eq!(ids(path, "https://example.com/D-012"), ["D-012"]);
        }
    }

    /// Some of these are no code spans, but the advice is to write one.
    #[test]
    fn an_id_in_backticks_counts_nowhere_in_markdown() {
        let text = "---\nx: '`D-001`'\n---\n<!-- `D-002` -->\n\n<div>\n`D-003` D-004\n</div>\n";
        assert_eq!(ids("a.md", text), ["D-004"]);
        assert_eq!(
            ids("a.md", "<!-- `D-012` `D-005 D-006` -->"),
            ["D-005", "D-006"]
        );
        assert_eq!(ids("a.rs", "// `D-001`"), ["D-001"]);
    }

    /// The name of a file is as good an example as an ID.
    #[test]
    fn a_word_in_backticks_with_an_id_counts_nowhere_in_markdown() {
        for word in [
            "docs/D-099.md",
            "D-097-x.md",
            "(D-099)",
            "D-099/D-098",
            "。D-099。",
        ] {
            for text in [
                format!("<!-- see `{word}` -->"),
                format!("x <!-- `{word}` --> x"),
                format!("<details>\n`{word}`\n</details>"),
                format!("---\nx: 'see `{word}`'\n---\n"),
            ] {
                assert_eq!(ids("a.md", &text), [""; 0], "{text}");
                assert_ne!(ids("a.md", &text.replace('`', "")), [""; 0], "{text}");
            }
        }
        for text in [
            "<!-- `x docs/D-099.md` -->",
            "<!-- `docs/D-099.md x` -->",
            "<!-- `docs/D-099.md -->",
            "<!-- docs/D-099.md` -->",
            // Between code spans, and not in one.
            "`x`/D-099/`x`",
            "`x`D-099`x`",
            "|[`x`](x)D-099|[`x`](x)|",
        ] {
            assert_eq!(ids("a.md", text), ["D-099"], "{text}");
        }
        let links = "[`x`](D-012.md)/[`x`](D-012.md)";
        assert_eq!(cited("a.md", links), [("D-012".to_owned(), 1, 2)]);
    }

    #[test]
    fn a_record_does_not_cite_itself_or_with_its_frontmatter() {
        let path = "docs/decisions/D-013-x.md";
        let text = "---\nid: D-013\ntitle: D-001\nstatus: open\n---\nD-013 D-012\n";
        assert_eq!(cited(path, text), [("D-012".to_owned(), 6, 1)]);
        // Its name and its ID differ, and either may be the wrong one.
        let other = text.replace("id: D-013", "id: D-014") + "D-014";
        assert_eq!(ids(path, &other), ["D-012"]);
        // This has an error already.
        assert_eq!(ids(path, "---\nid: D-013\nsupersedes: D-001"), [""; 0]);
        // Not a record.
        assert_eq!(ids("docs/x.md", text), ["D-013", "D-001", "D-012"]);
    }

    #[test]
    fn a_binary_file_cites_nothing() {
        assert_eq!(ids("a.bin", "D-012\0"), [""; 0]);
    }
}
