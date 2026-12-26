//! Follows `@path` imports, which agents load along with the file that has them.
//!
//! The rules are those that Claude Code documents. Gemini CLI's are close enough
//! for one set to serve both.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

use crate::conflicts;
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

const READ_BEFORE: &str = "only files that have been read are searched";

/// Follows imports from any number of entry files. Each file is read only once,
/// and no two are in memory at the same time (E-003).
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
    /// given only for the first of them, except where it hides the real size.
    pub not_counted: Vec<NotCounted>,
    /// Imported text files that are too large to read. If there are any, the
    /// entry file is far larger than `tokens` says.
    pub too_large: Vec<FilePath>,
    /// Files with a merge conflict, each with the line of the first. A record is not here,
    /// unless an entry file imports it: see `Records::conflicts`.
    pub conflicts: Vec<(FilePath, usize)>,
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
    /// Nothing is at this path from the top of the repository.
    Missing(PathBuf),
    BrokenLink,
    /// The path has a backslash that does not escape a space.
    Backslash,
    Home,
    Outside {
        /// Whether the import has a relative path that leads out by itself,
        /// rather than an absolute one or a symlink.
        by_relative_path: bool,
    },
    /// The import is one more than agents follow from this entry file.
    TooDeep {
        entry: FilePath,
        most: usize,
    },
    Binary,
    /// The file is too large to read, so the size of this entry file is unknown.
    TooLarge {
        entry: FilePath,
        /// Starts with "it", and is safe to print.
        explanation: String,
    },
    NotAFile,
    /// The system's own explanation, which is not safe to print.
    Unreadable(String),
}

struct File {
    path: FilePath,
    /// Known once the file has been read.
    contents: Option<Contents>,
}

struct Contents {
    tokens: usize,
    is_binary: bool,
    /// The line of the first merge conflict.
    conflict: Option<usize>,
    /// The imports that lead to a file, one for each file.
    imports: Vec<Import>,
    /// Those that lead to none, before anyone has looked up why.
    unresolved: Vec<Absent>,
    /// What came of that, once somebody asked. See `Imports::absent_from`.
    absent: OnceCell<Vec<Absent>>,
}

/// Something that an import would bring in, but that is not there now.
#[derive(Clone)]
pub enum Absent {
    /// Nothing is at this path from the top of the repository.
    Missing(PathBuf),
    /// Nothing is at this path either, and nothing was reported, because the text may
    /// be no import, such as `@name`. Given only if a sparse checkout left files out.
    Mentioned(PathBuf),
    /// Nothing is at the path, but it is inside this submodule or nested repository,
    /// which may not be checked out, or be at another commit.
    InNested(PathBuf),
    /// Something is there, but cannot be followed or read.
    Unreadable,
}

struct Import {
    text: String,
    /// The position of the file.
    target: usize,
    reported: bool,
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
        let first = self.position(self.repo.locate(entry)?);
        let not_counted = self.read(first)?;
        let mut load = Load {
            files: vec![(entry.clone(), self.contents(first).tokens)],
            not_counted,
            too_large: Vec::new(),
            conflicts: Vec::from_iter(self.conflict_in(first)),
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
                for index in 0..self.contents(position).imports.len() {
                    let target = self.contents(position).imports[index].target;
                    if seen[target] {
                        continue;
                    }
                    let is_too_deep = hops == MAX_HOPS;
                    let reason = if is_too_deep {
                        Some(Reason::TooDeep {
                            entry: entry.clone(),
                            most: MAX_HOPS,
                        })
                    } else {
                        seen[target] = true;
                        self.count(target, entry, &mut load)
                    };
                    seen.resize(self.files.len(), false);
                    let Some(reason) = reason else {
                        next.push(target);
                        continue;
                    };
                    let hides_size = matches!(reason, Reason::TooLarge { .. });
                    let file = &mut self.files[position];
                    let contents = file.contents.as_mut().expect(READ_BEFORE);
                    let import = &mut contents.imports[index];
                    let reported = if is_too_deep {
                        &mut import.reported_as_too_deep
                    } else {
                        &mut import.reported
                    };
                    if !std::mem::replace(reported, true) || hides_size {
                        load.not_counted.push(NotCounted {
                            file: file.path.clone(),
                            import: import.text.clone(),
                            reason,
                        });
                    }
                }
            }
            current = next;
        }
        Ok(load)
    }

    /// The files that agents load for an entry file, which `follow` must have
    /// read, by the path that `Repo::locate` gives. Each has its tokens, unless
    /// it could not be read. With `without`, this leaves out that file and
    /// whatever only it brings in. Imports are followed only as far as the caller
    /// asks for more files.
    pub fn loaded<'a>(
        &'a self,
        entry: &'a FilePath,
        without: Option<&'a FilePath>,
    ) -> impl Iterator<Item = (&'a FilePath, Option<usize>)> {
        let position = |path| self.positions.get(path).copied();
        let mut seen = vec![false; self.files.len()];
        if let Some(without) = without.and_then(position) {
            seen[without] = true;
        }
        // Each with its hops, the nearest first.
        let mut found = Vec::new();
        if let Some(entry) = position(entry).filter(|&entry| !seen[entry]) {
            seen[entry] = true;
            found.push((entry, 0));
        }
        let mut given = 0;
        let mut followed = 0;
        std::iter::from_fn(move || {
            while given == found.len() {
                let &(position, hops) = found.get(followed)?;
                followed += 1;
                let contents = self.files[position].contents.as_ref();
                for import in contents.map_or(&[][..], |contents| &contents.imports) {
                    let target = self.files[import.target].contents.as_ref();
                    let is_binary = target.is_some_and(|target| target.is_binary);
                    let is_new = !std::mem::replace(&mut seen[import.target], true);
                    if is_new && !is_binary && hops < MAX_HOPS {
                        found.push((import.target, hops + 1));
                    }
                }
            }
            let File { path, contents } = &self.files[found[given].0];
            given += 1;
            Some((path, contents.as_ref().map(|contents| contents.tokens)))
        })
    }

    /// What may be missing from the size of an entry file, which `follow` must have
    /// read, given by the path that `Repo::locate` gives.
    pub fn absent<'a>(&'a self, entry: &'a FilePath) -> impl Iterator<Item = Absent> + 'a {
        self.loaded(entry, None).flat_map(|(path, tokens)| {
            let position = self.positions[path];
            let contents = self.files[position].contents.as_ref();
            let own = contents.map_or(&[][..], |contents| self.absent_from(contents));
            // A binary file counts for nothing, however large it is.
            let is_unreadable = tokens.is_none()
                && !matches!(
                    self.repo.read(path),
                    Err(ReadError::TooLarge {
                        is_binary: true,
                        ..
                    })
                );
            let unreadable = is_unreadable.then_some(Absent::Unreadable);
            own.iter().cloned().chain(unreadable)
        })
    }

    /// Adds an imported file to what an entry file loads, or gives the reason
    /// why it does not count.
    fn count(&mut self, target: usize, entry: &FilePath, load: &mut Load) -> Option<Reason> {
        let path = self.files[target].path.clone();
        match self.read(target) {
            Ok(not_counted) => load.not_counted.extend(not_counted),
            Err(ReadError::TooLarge {
                is_binary: true, ..
            }) => return Some(Reason::Binary),
            Err(error @ ReadError::TooLarge { .. }) => {
                load.too_large.push(path);
                return Some(Reason::TooLarge {
                    entry: entry.clone(),
                    explanation: error.explain().0,
                });
            }
            Err(ReadError::Io(error)) => return Some(Reason::Unreadable(error.to_string())),
            Err(_) => {
                // The file was there a moment ago.
                let changed = "it changed while it was being read";
                return Some(Reason::Unreadable(changed.to_owned()));
            }
        }
        let contents = self.contents(target);
        if contents.is_binary {
            return Some(Reason::Binary);
        }
        load.files.push((path, contents.tokens));
        load.conflicts.extend(self.conflict_in(target));
        None
    }

    fn conflict_in(&self, position: usize) -> Option<(FilePath, usize)> {
        let line = self.contents(position).conflict?;
        Some((self.files[position].path.clone(), line))
    }

    /// The position of a file that `Repo::locate` found.
    fn position(&mut self, path: FilePath) -> usize {
        *self.positions.entry(path).or_insert_with_key(|path| {
            self.files.push(File {
                path: path.clone(),
                contents: None,
            });
            self.files.len() - 1
        })
    }

    fn contents(&self, position: usize) -> &Contents {
        let contents = self.files[position].contents.as_ref();
        contents.expect(READ_BEFORE)
    }

    /// Reads a file, finds the files that it imports, and returns the imports
    /// that lead to none. Does nothing if it was read before.
    fn read(&mut self, position: usize) -> Result<Vec<NotCounted>, ReadError> {
        if self.files[position].contents.is_some() {
            return Ok(Vec::new());
        }
        let file = self.files[position].path.clone();
        let bytes = self.repo.read(&file)?;
        let is_binary = tokens::is_binary(&bytes);
        let mut conflict = None;
        let (imports, not_counted, mentioned) = if is_binary {
            (Vec::new(), Vec::new(), Vec::new())
        } else {
            let text = String::from_utf8_lossy(&bytes);
            conflict = conflicts::first_in(&file, &text);
            self.look_up_imports(&file, &text)
        };
        let absent = not_counted.iter().filter_map(|own| match &own.reason {
            Reason::Missing(path) => Some(Absent::Missing(path.clone())),
            Reason::BrokenLink | Reason::Unreadable(_) => Some(Absent::Unreadable),
            _ => None,
        });
        let mentioned = mentioned.into_iter().map(Absent::Mentioned);
        let unresolved = absent.chain(mentioned).collect();
        self.files[position].contents = Some(Contents {
            tokens: tokens::estimate(&bytes),
            is_binary,
            conflict,
            unresolved,
            absent: OnceCell::new(),
            imports,
        });
        Ok(not_counted)
    }

    /// The imports of a file that lead to nothing here, but may do on another machine or
    /// tomorrow. This looks them up again, so it waits until somebody asks: only a
    /// baseline needs it.
    fn absent_from<'a>(&self, contents: &'a Contents) -> &'a [Absent] {
        let is_sparse = !self.repo.left_out().is_empty();
        let matters = is_sparse || !self.repo.nested().is_empty();
        let in_nested = |path: &Path| {
            let nested = self.repo.nested_around(path)?;
            Some(Absent::InNested(nested.to_owned()))
        };
        // The others lead to a folder.
        let is_missing = |path: &Path| matches!(self.repo.locate(path), Err(ReadError::Missing));
        let look_up = |own: &Absent| match own {
            Absent::Missing(path) => in_nested(path).or_else(|| Some(own.clone())),
            Absent::Mentioned(path) if matters && is_missing(path) => {
                in_nested(path).or_else(|| is_sparse.then(|| own.clone()))
            }
            Absent::Mentioned(_) => None,
            Absent::InNested(_) | Absent::Unreadable => Some(own.clone()),
        };
        let find = || contents.unresolved.iter().filter_map(look_up).collect();
        contents.absent.get_or_init(find)
    }

    /// Finds the files that a text file imports, without reading them, the imports
    /// that lead to none, and the paths of what looks less like an import and leads to
    /// none either.
    fn look_up_imports(
        &mut self,
        file: &FilePath,
        text: &str,
    ) -> (Vec<Import>, Vec<NotCounted>, Vec<PathBuf>) {
        // For a file reached by a symlink, this is the folder of the real one.
        let folder = file.as_ref().parent().unwrap_or(Path::new(""));
        let mut imports = Vec::new();
        let mut targets = HashSet::new();
        let mut left_out = HashSet::new();
        let mut not_counted = Vec::new();
        let mut mentioned = Vec::new();
        for spellings in find_imports(text) {
            match look_up(self.repo, folder, &spellings) {
                Ok((text, path)) => {
                    let target = self.position(path);
                    if targets.insert(target) {
                        imports.push(Import {
                            text: text.to_owned(),
                            target,
                            reported: false,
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
                Err(Some(_)) => {}
                Err(None) => {
                    let plainest = spellings.last().filter(|text| !is_pattern(text));
                    mentioned.extend(plainest.map(|text| join(folder, &unescape(text))));
                }
            }
        }
        (imports, not_counted, mentioned)
    }
}

/// Finds the file for the first spelling that leads to one. If none does, gives
/// the reason for the plainest one that has any. No reason means that the text is
/// not an import, but a mention such as `@name`.
fn look_up<'t>(
    repo: &Repo,
    folder: &Path,
    spellings: &[&'t str],
) -> Result<(&'t str, FilePath), Option<(&'t str, Reason)>> {
    let mut problem = None;
    for &text in spellings {
        match locate(repo, folder, text) {
            Ok(path) => return Ok((text, path)),
            Err(Some(reason)) => problem = Some((text, reason)),
            Err(None) => {}
        }
    }
    Err(problem)
}

/// Finds the file that an import in this folder leads to. If there is none,
/// gives the reason, or nothing if the text does not look like an import.
fn locate(repo: &Repo, folder: &Path, text: &str) -> Result<FilePath, Option<Reason>> {
    let is_pattern = is_pattern(text);
    let extension = Path::new(text).extension();
    let is_markdown = !is_pattern && extension.is_some_and(|name| name.eq_ignore_ascii_case("md"));
    if let Some(rest) = text.strip_prefix("~/") {
        // Many projects also write `@~/components/Button` for their own folder.
        let is_hidden = rest.starts_with('.') && !rest.trim_matches('.').is_empty();
        let is_import = is_markdown || is_hidden && !is_pattern;
        return Err(is_import.then_some(Reason::Home));
    }
    let path = unescape(text);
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
    let outside = |is_import: bool, by_relative_path: bool| {
        Err(is_import.then_some(Reason::Outside { by_relative_path }))
    };
    if has_drive && !cfg!(windows) {
        return outside(is_markdown, false);
    }
    let path = if is_absolute {
        PathBuf::from(path)
    } else {
        join(folder, &path)
    };
    let leaves = path.starts_with("..");
    let may_leave = is_absolute || leaves;
    repo.locate(&path).or_else(|error| match error {
        ReadError::Missing => Err(is_markdown.then(|| Reason::Missing(path.clone()))),
        ReadError::Folder => Err(None),
        ReadError::BrokenLink => Err(Some(Reason::BrokenLink)),
        ReadError::NotAFile => Err(Some(Reason::NotAFile)),
        // Only reading a file finds this, and this does not read it.
        ReadError::TooLarge { .. } => Err(Some(Reason::Unreadable(error.explain().0))),
        ReadError::Outside => outside(
            is_markdown || !is_absolute && !is_pattern && path.file_name().is_some(),
            leaves,
        ),
        // What the system says about other folders differs between machines.
        ReadError::Io(_) if may_leave => {
            outside(is_markdown || !is_absolute && !is_pattern, leaves)
        }
        ReadError::Io(error) => {
            use std::io::ErrorKind::{InvalidFilename, InvalidInput};
            let is_name = !matches!(error.kind(), InvalidFilename | InvalidInput);
            Err(is_name.then(|| Reason::Unreadable(error.to_string())))
        }
    })
}

/// Whether text stands for other names, such as `@src/**/*.md` or `@<name>.md`.
fn is_pattern(text: &str) -> bool {
    text.contains(['*', '<', '>', '{', '}'])
}

/// The path that an import means, in which only spaces can be escaped.
fn unescape(text: &str) -> String {
    text.replace(r"\ ", " ")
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

    /// E-133. Only a baseline needs to know why, and nobody else should wait for it.
    #[test]
    fn missing_imports_are_looked_up_only_when_asked_about() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("AGENTS.md"), "@lib/a.md\n").unwrap();
        std::fs::create_dir(folder.path().join("lib")).unwrap();
        let repo = Repo::with_files(folder.path(), &["AGENTS.md", "lib/"]);
        let entry = repo.files()[0].clone();
        let mut imports = Imports::new(&repo);
        imports.follow(&entry).unwrap();
        let is_looked_up = |imports: &Imports| {
            let contents = imports.files[0].contents.as_ref();
            contents.unwrap().absent.get().is_some()
        };
        assert!(!is_looked_up(&imports));
        let absent: Vec<_> = imports.absent(&entry).collect();
        assert!(is_looked_up(&imports));
        assert!(matches!(&*absent, [Absent::InNested(path)] if path == Path::new("lib")));
    }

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
