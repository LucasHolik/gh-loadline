//! Finds the IDs of records in text, such as `// See D-012`.

use std::collections::HashMap;

use crate::frontmatter;
use crate::markdown::Markdown;
use crate::records::{FEWEST_DIGITS, Records};
use crate::repo::{FilePath, ReadError, Repo};
use crate::text::Lines;
use crate::tokens;

/// Finds citations of the records of a repository.
pub struct Citations<'r> {
    records: &'r Records,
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

impl<'r> Citations<'r> {
    pub fn new(records: &'r Records) -> Self {
        let longest = records.prefixes().iter().map(String::len).max();
        Self {
            records,
            longest_prefix: longest.unwrap_or(0),
        }
    }

    /// Reads one file, and finds the IDs that it cites. A binary file has none.
    #[allow(dead_code, reason = "for `context`")]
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
    /// frontmatter of a record and its own ID. An ID that only a link leads to
    /// counts if its record exists.
    pub fn in_text(&self, path: &FilePath, text: &str) -> Vec<Citation> {
        let own_ids = self.records.ids_in(path);
        let start = own_ids.and_then(|_| {
            let document = frontmatter::split(text)?;
            Some(document.body_start().unwrap_or(text.len()))
        });
        let mut ids = self.ids(text, start.unwrap_or(0)).peekable();
        // Reading Markdown is slow, and most files cite nothing.
        let is_markdown = path.is_markdown() && ids.peek().is_some();
        let markdown = is_markdown.then(|| Markdown::parse(text));
        let mut lines = Lines::new(text);
        let mut known: HashMap<&str, usize> = HashMap::new();
        let mut found: Vec<Citation> = Vec::new();
        for (place, id) in ids {
            let is_own = own_ids.is_some_and(|own| own.iter().any(|own| own == id));
            let is_left_out = markdown.as_ref().is_some_and(|markdown| {
                markdown.is_code(place)
                    || markdown.is_destination(place) && !self.records.exists(id)
            });
            if is_own || is_left_out {
                continue;
            }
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
            let is_known = self.records.prefixes().contains(&text[first..hyphen]);
            let previous = text[start..first].chars().next_back();
            let is_start = !previous
                .is_some_and(|previous| previous.is_alphanumeric() || "-_".contains(previous));
            (is_known && is_start).then(|| (first, &text[first..hyphen + 1 + digits]))
        })
    }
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
        let expected = ["D-012", "D-002", "D-003", "D-006"];
        assert_eq!(ids("a.md", text), expected);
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
