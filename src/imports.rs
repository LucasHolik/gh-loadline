//! Follows `@path` imports, which agents load along with the file that has them.
//!
//! The rules are those that Claude Code documents. Gemini CLI's are close enough
//! for one set to serve both.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

use crate::repo::{FilePath, ReadError, Repo};
use crate::tokens;

/// How many imports agents follow in a row, starting from the entry file.
const MAX_HOPS: usize = 4;
/// Longer text is not a path. This keeps the work small when a file has a huge
/// amount of text without spaces.
const LONGEST_PATH: usize = 1_024;
/// No common file system allows longer names. Systems differ in what they say
/// about one.
const LONGEST_NAME: usize = 255;
/// How much of a file Git searches for a zero byte, to tell if it is binary.
const BINARY_SAMPLE: usize = 8_000;

/// Follows imports from any number of entry files, reading each file only once.
pub struct Imports<'r> {
    repo: &'r Repo,
    files: Vec<File>,
    /// Where each file is in `files`, by the path that `Repo::locate` gives.
    positions: HashMap<FilePath, usize>,
}

/// What an agent loads for one entry file.
pub struct Load {
    /// Each file with its tokens, starting with the entry file.
    pub files: Vec<(FilePath, usize)>,
    /// Imports that were left out. One that several entry files lead to is
    /// given only for the first of them.
    pub not_counted: Vec<NotCounted>,
}

pub struct NotCounted {
    /// The file that has the import.
    pub file: FilePath,
    /// The import as it was written, without the `@`.
    pub import: String,
    pub reason: Reason,
}

/// Why an import was not counted.
#[derive(Debug, PartialEq)]
pub enum Reason {
    Missing,
    BrokenLink,
    /// The path has a backslash that does not escape a space.
    Backslash,
    Home,
    Outside,
    /// The import is one more than agents follow from this entry file.
    TooDeep {
        entry: FilePath,
        most: usize,
    },
    Binary,
    NotAFile,
    /// The system's own explanation, which is not safe to print.
    Unreadable(String),
}

struct File {
    path: FilePath,
    tokens: usize,
    is_binary: bool,
    /// The contents, until the imports in them have been looked up.
    unsearched: Option<String>,
    imports: Vec<Import>,
}

/// An import that leads to a file.
struct Import {
    text: String,
    target: usize,
    reported_as_too_deep: bool,
}

impl Load {
    pub fn tokens(&self) -> usize {
        self.files.iter().map(|(_, tokens)| tokens).sum()
    }
}

impl<'r> Imports<'r> {
    pub fn new(repo: &'r Repo) -> Self {
        Self {
            repo,
            files: Vec::new(),
            positions: HashMap::new(),
        }
    }

    /// Finds everything that agents load for an entry file. Each file counts
    /// once, however many imports lead to it. Fails only if the entry file
    /// itself cannot be read.
    pub fn follow(&mut self, entry: &FilePath) -> Result<Load, ReadError> {
        let first = self.open(self.repo.locate(entry)?)?;
        let mut load = Load {
            files: vec![(entry.clone(), self.files[first].tokens)],
            not_counted: Vec::new(),
        };
        // By position, because a set would be slow where many files import many.
        let mut seen = vec![false; self.files.len()];
        seen[first] = true;
        let mut current = vec![first];
        // One hop at a time, so that a file with a long and a short route is
        // reached by the short one.
        for hops in 0..=MAX_HOPS {
            let mut next = Vec::new();
            for position in current {
                load.not_counted.extend(self.look_up_imports(position));
                seen.resize(self.files.len(), false);
                for index in 0..self.files[position].imports.len() {
                    let import = &mut self.files[position].imports[index];
                    let target = import.target;
                    if seen[target] {
                        continue;
                    }
                    if hops < MAX_HOPS {
                        seen[target] = true;
                        let file = &self.files[target];
                        load.files.push((file.path.clone(), file.tokens));
                        next.push(target);
                    } else if !import.reported_as_too_deep {
                        import.reported_as_too_deep = true;
                        let import = import.text.clone();
                        load.not_counted.push(NotCounted {
                            file: self.files[position].path.clone(),
                            import,
                            reason: Reason::TooDeep {
                                entry: entry.clone(),
                                most: MAX_HOPS,
                            },
                        });
                    }
                }
            }
            current = next;
        }
        Ok(load)
    }

    /// Reads a file that `Repo::locate` found, unless it was read before.
    fn open(&mut self, path: FilePath) -> Result<usize, ReadError> {
        if let Some(&position) = self.positions.get(&path) {
            return Ok(position);
        }
        let contents = self.repo.read(&path)?;
        let is_binary = contents.iter().take(BINARY_SAMPLE).any(|&byte| byte == 0);
        let position = self.files.len();
        self.files.push(File {
            path: path.clone(),
            tokens: tokens::estimate(&contents),
            is_binary,
            unsearched: (!is_binary).then(|| String::from_utf8_lossy(&contents).into_owned()),
            imports: Vec::new(),
        });
        self.positions.insert(path, position);
        Ok(position)
    }

    /// Finds the files that a file imports, and returns the imports that lead
    /// to none. Does nothing the second time.
    fn look_up_imports(&mut self, position: usize) -> Vec<NotCounted> {
        let Some(contents) = self.files[position].unsearched.take() else {
            return Vec::new();
        };
        let file = self.files[position].path.clone();
        // For a file reached by a symlink, this is the folder of the real one.
        let folder = file.as_ref().parent().unwrap_or(Path::new(""));
        let mut imports = Vec::new();
        let mut targets = HashSet::new();
        let mut left_out = HashSet::new();
        let mut not_counted = Vec::new();
        for spellings in find_imports(&contents) {
            match self.look_up(folder, &spellings) {
                Ok((text, target)) => {
                    if targets.insert(target) {
                        imports.push(Import {
                            text: text.to_owned(),
                            target,
                            reported_as_too_deep: false,
                        });
                    }
                }
                // `@gone.md` and `@gone.md,` are one import.
                Err(Some((text, reason))) if left_out.insert(text) => {
                    not_counted.push(NotCounted {
                        file: file.clone(),
                        import: text.to_owned(),
                        reason,
                    });
                }
                Err(_) => {}
            }
        }
        self.files[position].imports = imports;
        not_counted
    }

    /// Opens the first spelling that leads to a file. If none does, gives the
    /// reason for the plainest one that has any. No reason means that the text
    /// is not an import, but a mention such as `@name`.
    fn look_up<'t>(
        &mut self,
        folder: &Path,
        spellings: &[&'t str],
    ) -> Result<(&'t str, usize), Option<(&'t str, Reason)>> {
        let mut problem = None;
        for &text in spellings {
            let opened = locate(self.repo, folder, text).and_then(|path| {
                self.open(path)
                    .map_err(|error| Some(Reason::Unreadable(explain(error))))
            });
            match opened {
                Ok(target) if self.files[target].is_binary => {
                    return Err(Some((text, Reason::Binary)));
                }
                Ok(target) => return Ok((text, target)),
                Err(Some(reason)) => problem = Some((text, reason)),
                Err(None) => {}
            }
        }
        Err(problem)
    }
}

/// Finds the file that an import in this folder leads to. If there is none,
/// gives the reason, or nothing if the text does not look like an import.
fn locate(repo: &Repo, folder: &Path, text: &str) -> Result<FilePath, Option<Reason>> {
    // Such as `@src/**/*.md` or `@<name>.md`, which stand for other names.
    let is_pattern = text.contains(['*', '<', '>', '{', '}']);
    let extension = Path::new(text).extension();
    let is_markdown = !is_pattern && extension.is_some_and(|name| name.eq_ignore_ascii_case("md"));
    if let Some(rest) = text.strip_prefix("~/") {
        // Many projects also write `@~/components/Button` for their own folder.
        let is_hidden = rest.starts_with('.') && !rest.trim_matches('.').is_empty();
        let is_import = is_markdown || is_hidden && !is_pattern;
        return Err(is_import.then_some(Reason::Home));
    }
    let path = text.replace(r"\ ", " ");
    // Windows separates folders with these too, but agents do not.
    if path.contains('\\') {
        return Err(is_markdown.then_some(Reason::Backslash));
    }
    if path.split('/').any(|name| name.len() > LONGEST_NAME) {
        return Err(None);
    }

    let has_drive =
        matches!(path.as_bytes(), [drive, b':', b'/', ..] if drive.is_ascii_alphabetic());
    let is_absolute = has_drive || path.starts_with('/');
    // Many projects write `@/components/Button` for a folder of their own.
    let outside = |is_import: bool| Err(is_import.then_some(Reason::Outside));
    if has_drive && !cfg!(windows) {
        return outside(is_markdown);
    }
    let path = if is_absolute {
        PathBuf::from(path)
    } else {
        join(folder, &path)
    };
    let may_leave = is_absolute || path.starts_with("..");
    repo.locate(&path).or_else(|error| match error {
        ReadError::Missing => Err(is_markdown.then_some(Reason::Missing)),
        ReadError::Folder => Err(None),
        ReadError::BrokenLink => Err(Some(Reason::BrokenLink)),
        ReadError::NotAFile => Err(Some(Reason::NotAFile)),
        ReadError::Outside => {
            outside(is_markdown || !is_absolute && !is_pattern && path.file_name().is_some())
        }
        // What the system says about other folders differs between machines.
        ReadError::Io(_) if may_leave => outside(is_markdown || !is_absolute && !is_pattern),
        ReadError::Io(error) => {
            use std::io::ErrorKind::{InvalidFilename, InvalidInput};
            let is_name = !matches!(error.kind(), InvalidFilename | InvalidInput);
            Err(is_name.then(|| Reason::Unreadable(error.to_string())))
        }
    })
}

fn explain(error: ReadError) -> String {
    match error {
        ReadError::Io(error) => error.to_string(),
        // The file was there a moment ago.
        _ => "it changed while it was being read".to_owned(),
    }
}

/// Joins a relative path to a folder, taking `..` as the folder above in the
/// path. This is what agents do. Unix itself would first follow a symlink, and
/// would need the folder before the `..` to exist.
fn join(folder: &Path, path: &str) -> PathBuf {
    let mut joined = folder.to_path_buf();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." if joined.file_name().is_some() => {
                joined.pop();
            }
            part => joined.push(part),
        }
    }
    joined
}

/// Finds the text that may be an import: what follows each `@` that starts a
/// piece of text or comes after whitespace, up to the next whitespace. Gives the
/// spellings to try for each, from the text as written to the plainest.
fn find_imports(contents: &str) -> Vec<Vec<&str>> {
    let contents = contents.strip_prefix('\u{feff}').unwrap_or(contents);
    let mut found = Vec::new();
    let mut known = HashSet::new();
    for text in text_outside_code_and_comments(contents) {
        let mut from = text.start;
        while let Some(offset) = contents[from..text.end].find('@') {
            let at = from + offset;
            from = at + 1;
            let before = contents[..at].chars().next_back();
            let starts = if at == text.start {
                before != Some('\\')
            } else {
                before.is_some_and(char::is_whitespace)
            };
            if !starts {
                continue;
            }
            let written = path_at_start(&contents[from..]);
            // The text may end sooner, as in `**@a.md**` or a table. Trying the
            // written path first finds names such as `__init__.py`.
            let end = text.end.min(from + written.len());
            let bare = &contents[from..end];
            from = end;
            if !written.is_empty() && known.insert((written, bare)) {
                let mut spellings = Vec::new();
                for path in [written, bare] {
                    let trimmed = path.trim_end_matches(['.', ',', ';', ':', '!', '?', ')']);
                    let without_heading = trimmed.split('#').next().unwrap_or_default();
                    for spelling in [path, trimmed, without_heading] {
                        if !spelling.is_empty() && !spellings.contains(&spelling) {
                            spellings.push(spelling);
                        }
                    }
                }
                found.push(spellings);
            }
        }
    }
    found
}

/// The text up to the first whitespace that is not an escaped space.
fn path_at_start(text: &str) -> &str {
    let mut escaped = false;
    for (index, character) in text.char_indices() {
        let is_end = character.is_whitespace() && !(escaped && character == ' ');
        if is_end || index >= LONGEST_PATH {
            return &text[..index];
        }
        escaped = character == '\\';
    }
    text
}

/// Finds the pieces of a Markdown file's text that can hold imports. Each is a
/// run of text without other Markdown in it.
fn text_outside_code_and_comments(contents: &str) -> Vec<Range<usize>> {
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH;
    let mut pieces: Vec<Range<usize>> = Vec::new();
    let mut in_code = false;
    let mut after_text = false;
    for (event, range) in Parser::new_ext(contents, options).into_offset_iter() {
        let continues = std::mem::take(&mut after_text);
        match event {
            Event::Start(Tag::CodeBlock(_)) => in_code = true,
            Event::End(TagEnd::CodeBlock) => in_code = false,
            Event::Start(Tag::HtmlBlock) => outside_comments(contents, range, &mut pieces),
            Event::Text(_) if !in_code => {
                // The parser also splits text where nothing separates it, such
                // as at an underscore.
                match pieces.last_mut() {
                    Some(last) if continues => last.end = range.end,
                    _ => pieces.push(range),
                }
                after_text = true;
            }
            _ => {}
        }
    }
    pieces
}

/// Adds the parts of an HTML block that are not comments. One that is never
/// closed runs to the end.
fn outside_comments(contents: &str, block: Range<usize>, pieces: &mut Vec<Range<usize>>) {
    let mut from = block.start;
    while let Some(offset) = contents[from..block.end].find("<!--") {
        let comment = from + offset;
        pieces.push(from..comment);
        // `<!-->` is a whole comment.
        let inside = comment + "<!".len();
        match contents[inside..block.end].find("-->") {
            Some(length) => from = inside + length + "-->".len(),
            None => return,
        }
    }
    pieces.push(from..block.end);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The import as written, for each one found.
    fn found(contents: &str) -> Vec<&str> {
        find_imports(contents)
            .iter()
            .map(|spellings| spellings[0])
            .collect()
    }

    #[test]
    fn imports_start_the_text_or_follow_whitespace() {
        assert_eq!(
            found("@a.md b @c.md\n@d.md\t@e.md"),
            ["a.md", "c.md", "d.md", "e.md"]
        );
        assert_eq!(found("\u{feff}@a.md\r\n@b.md\r\n"), ["a.md", "b.md"]);
        let none = "me@example.com (@a.md) \"@b.md\" '@c.md' x/@d.md \\@e.md\n\n\\@f.md\n\n@ g.md";
        assert_eq!(found(none), [""; 0]);
    }

    /// The parser ends a piece of text at each of these characters, but agents
    /// see no gap there.
    #[test]
    fn an_import_does_not_start_where_only_the_parser_splits_text() {
        assert_eq!(found("x_@a.md x*@a.md x~~@a.md x[@a.md x]@a.md"), [""; 0]);
    }

    /// E-022.
    #[test]
    fn code_and_comments_have_no_imports() {
        for contents in [
            "a `@a.md` b ``x ` @a.md`` `\n @a.md`",
            "```\n@a.md\n```",
            "~~~md\n@a.md\n```\n@a.md\n~~~",
            "text\n\n```\n@a.md\n\n@a.md",
            "- item\n\n  ```\n  @a.md\n  ```\n",
            "> ```\n> @a.md\n> ```",
            "text\n\n    @a.md\n\n\t@a.md",
            "<!-- @a.md -->",
            "<!--\n@a.md\n\n@a.md\n-->",
            "<!-- never closed\n\n@a.md",
            "> <!--\n> @a.md\n> -->",
            "text <!-- @a.md\n @a.md --> text",
            "<div>\n<!-- @a.md --> <!-- @a.md -->\n</div>",
        ] {
            assert_eq!(found(contents), [""; 0], "{contents:?}");
        }
    }

    /// E-022.
    #[test]
    fn text_around_code_and_comments_has_imports() {
        for contents in [
            "`code` @a.md `code`",
            "```\ncode\n```\n@a.md",
            "> ```\n> code\n\n@a.md",
            "<!-- note --> @a.md",
            "<!-- note -->@a.md<!-- note -->",
            "<!--> @a.md",
            "text <!-- note --> @a.md",
            "<!-- one\n\ntwo -->\n@a.md",
            "text <!-- never closed, so it is only text @a.md",
            "<details>\n@a.md\n</details>",
            "not `code @a.md",
        ] {
            let imports = find_imports(contents);
            assert_eq!(imports.len(), 1, "{contents:?}");
            assert!(imports[0].contains(&"a.md"), "{contents:?}");
        }
    }

    #[test]
    fn imports_may_be_anywhere_in_the_text() {
        for contents in [
            "- @a.md",
            "1. x\n   - [ ] @a.md",
            "> @a.md",
            ">@a.md",
            "# @a.md",
            "@a.md\n===",
            "x\n@a.md  \ny",
            "**@a.md**",
            "_see @a.md_",
            "~~@a.md~~",
            "[@a.md](b.md)",
            "@a.md\\\nx",
            "|x|y|\n|-|-|\n|@a.md|z|",
            "|@a.md|\n|-|",
        ] {
            let imports = find_imports(contents);
            assert_eq!(imports.len(), 1, "{contents:?}");
            assert!(imports[0].contains(&"a.md"), "{contents:?}");
        }
        // Agents never see where a link leads as text.
        assert_eq!(found("[x](b.md \" @a.md\")\n\n[y]: @a.md"), [""; 0]);
    }

    /// E-025.
    #[test]
    fn only_an_escaped_space_is_part_of_a_path() {
        assert_eq!(
            found(r"@My\ Notes\ 2.md x @a b.md"),
            [r"My\ Notes\ 2.md", "a"]
        );
        assert_eq!(found("@a\\\tb.md @c\u{a0}d.md"), ["a\\", "c"]);
        assert_eq!(found("@my_long_file.md"), ["my_long_file.md"]);
    }

    #[test]
    fn the_written_path_is_tried_before_plainer_ones() {
        assert_eq!(find_imports("(see @a.md)."), [["a.md).", "a.md"]]);
        assert_eq!(
            find_imports("@a.md#top, x"),
            [["a.md#top,", "a.md#top", "a.md"]]
        );
        assert_eq!(find_imports("**@a.md**"), [["a.md**", "a.md"]]);
        assert_eq!(find_imports("@__init__.py"), [["__init__.py"]]);
        assert_eq!(
            find_imports("@... @. @#top"),
            [vec!["..."], vec!["."], vec!["#top"]]
        );
    }

    #[test]
    fn paths_are_joined_as_text() {
        let join = |folder, path| join(Path::new(folder), path);
        assert_eq!(join("docs", "./a.md"), Path::new("docs/a.md"));
        assert_eq!(join("docs", "../gone/../a.md"), Path::new("a.md"));
        assert_eq!(join("docs", "../../repo//a.md"), Path::new("../repo/a.md"));
        assert_eq!(join("", "../../a.md"), Path::new("../../a.md"));
    }

    /// None of these may take quadratic time.
    #[test]
    fn hostile_text_is_searched_quickly() {
        let size = 400_000;
        let started = std::time::Instant::now();
        for piece in [
            "@",
            "@a",
            "**@a**",
            "@a ",
            "_@a_",
            "<!-- @a",
            "x <!-- @a",
            "[@a](",
            "> ",
            "|@a",
        ] {
            find_imports(&piece.repeat(size / piece.len()));
        }
        // Imports that each run on to the end of the file (`LONGEST_PATH`).
        find_imports(&"`x`@a".repeat(40_000));
        find_imports(&format!("<div>\n{}", "<!-- @a -->".repeat(size / 11)));
        find_imports(&format!("|a|\n|-|\n{}", "|@a|\n".repeat(size / 5)));
        assert!(started.elapsed().as_secs() < 30);
    }
}
