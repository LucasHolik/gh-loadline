//! Finds out what paths in documents lead to, for anyone who has the repository.
//! This goes by the files that Git lists, not by the disk, so the answer is the
//! same on every system, whatever it thinks of upper and lower case.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};

use crate::repo::{FilePath, ReadError, Repo, path_from_bytes, path_to_bytes};
use crate::text::is_unsafe;

/// Longer than any system allows. No link leads there, and Git is not asked.
const LONGEST_PATH: usize = 4_096;
const LONGEST_NAME: usize = 255;
/// How many folders at the start of a link are looked at to shorten it.
const MOST_FOLDERS_CUT: usize = 20;

/// Everything that a path can lead to. Paths are bytes from the top with forward
/// slashes, because only text has the same meaning on every platform.
///
/// What a sparse checkout left out exists too, because everybody else has it.
pub struct Targets<'r> {
    repo: &'r Repo,
    files: HashSet<&'r [u8]>,
    /// Those that hold a file or another repository, however deep.
    folders: HashSet<&'r [u8]>,
    /// The folders of other repositories in this one.
    nested: HashSet<&'r [u8]>,
    /// Made only if something is missing.
    names: OnceCell<Names<'r>>,
}

/// Where the text of a relative link leads, whether or not anything is there.
#[derive(Debug, PartialEq)]
pub struct Place {
    /// How many folders above the top this starts.
    above: usize,
    parts: Vec<Vec<u8>>,
}

/// What a path leads to. Each path here is from the top, after following links to
/// folders.
#[derive(Debug, PartialEq)]
pub enum Target {
    File(String),
    Folder(String),
    /// Out of this repository.
    Outside,
    /// In a submodule or another nested repository, which has files of its own.
    Nested,
    /// Through a symlink that cannot be followed, because a sparse checkout left out
    /// either the symlink or what it leads to.
    LeftOut,
    Missing(Missing),
}

/// A path that leads to nothing that Git lists.
#[derive(Clone, Debug, PartialEq)]
pub struct Missing(PathBuf);

/// The most useful thing to know about a path that leads nowhere.
#[derive(Clone, Debug, PartialEq)]
pub enum Reason {
    /// Git ignores it, so it may exist here but not for others.
    Ignored,
    /// This exists, and differs only in upper and lower case.
    OtherCase(String),
    /// There is nothing. This may be the only file with the same name, if that is
    /// Unicode.
    Absent { same_name: Option<String> },
}

struct Names<'r> {
    /// Each file and folder by its path in lower case.
    by_lower_case: HashMap<String, &'r [u8]>,
    /// Each file by its name, or nothing if several have it.
    by_name: HashMap<&'r [u8], Option<&'r [u8]>>,
}

impl<'r> Targets<'r> {
    pub fn new(repo: &'r Repo) -> Self {
        let bytes = |path: &'r Path| path_to_bytes(path);
        let files = repo.files().iter().chain(repo.left_out());
        let files = files.map(AsRef::as_ref);
        let nested = repo.nested().iter().map(PathBuf::as_path);
        let mut folders = HashSet::from([&b""[..]]);
        for path in files.clone().chain(nested.clone()) {
            for folder in path.ancestors().skip(1).filter_map(bytes) {
                // Those above it are known too.
                if !folders.insert(folder) {
                    break;
                }
            }
        }
        Self {
            repo,
            files: files.filter_map(bytes).collect(),
            folders,
            nested: nested.filter_map(bytes).collect(),
            names: OnceCell::new(),
        }
    }

    /// Finds what a link in a document leads to, as GitHub does. Nothing if it is
    /// not a relative path, such as a web address or only a heading, or is far too
    /// long to be one.
    pub fn of_link(&self, document: &FilePath, destination: &str) -> Option<Target> {
        if path_of(destination).len() > LONGEST_PATH {
            return None;
        }
        let place = Place::of_link(document, destination)?;
        if place.above > 0 {
            return Some(Target::Outside);
        }
        let parts: Vec<_> = place.parts.iter().map(Vec::as_slice).collect();
        Some(self.walk(&parts, false))
    }

    /// Finds what is at a path from the top that has no `..`. A path that is a link
    /// to a folder is the file that Git lists, unless this is about what is in it.
    pub fn at(&self, path: &str, is_about_contents: bool) -> Target {
        let parts: Vec<_> = parts_of(path.as_bytes()).collect();
        self.walk(&parts, is_about_contents)
    }

    /// Goes to a path one part at a time, through links to folders.
    fn walk(&self, parts: &[&[u8]], follows_last: bool) -> Target {
        let mut path = Vec::new();
        for (index, part) in parts.iter().enumerate() {
            let rest = &parts[index + 1..];
            join(&mut path, part);
            if self.nested.contains(&*path) {
                return Target::Nested;
            }
            if self.folders.contains(&*path) {
                continue;
            }
            let is_file = self.files.contains(&*path);
            if is_file && rest.is_empty() && !follows_last {
                return Target::File(text(&path));
            }
            // Git lists a link to a folder as a file.
            let folder = if is_file {
                path_from_bytes(&path).map(|link| self.repo.locate_folder(link))
            } else {
                None
            };
            match folder {
                Some(Err(ReadError::Outside)) => return Target::Outside,
                // Any broken symlink may lead to something that was left out.
                Some(Err(ReadError::Missing | ReadError::BrokenLink))
                    if !self.repo.left_out().is_empty() =>
                {
                    return Target::LeftOut;
                }
                Some(Ok(Some(folder))) => {
                    path = path_to_bytes(folder.as_ref()).unwrap_or_default().to_vec();
                    let is_nested = |end| self.nested.contains(&path[..end]);
                    let slashes = (0..path.len()).filter(|&end| path[end] == b'/');
                    if slashes.chain([path.len()]).any(is_nested) {
                        return Target::Nested;
                    }
                }
                _ if is_file && rest.is_empty() => return Target::File(text(&path)),
                _ => {
                    rest.iter().for_each(|part| join(&mut path, part));
                    return Target::Missing(Missing(path_from_bytes(&path).unwrap_or_default()));
                }
            }
        }
        Target::Folder(text(&path))
    }

    /// Finds the reason why each of these is missing. Give them all at once,
    /// because this asks Git, which is slow to start.
    pub fn explain(&self, missing: &[&Missing]) -> Vec<Reason> {
        if missing.is_empty() {
            return Vec::new();
        }
        let names = self.names.get_or_init(|| self.name_all());
        let mut reasons: Vec<_> = missing.iter().map(|own| names.nearest_to(own)).collect();
        // Where a file exists in other letter case, that is what to correct.
        let is_asked = |index: &usize| {
            matches!(reasons[*index], Reason::Absent { .. }) && can_ask(&missing[*index].0)
        };
        let asked: Vec<_> = (0..missing.len()).filter(is_asked).collect();
        let paths: Vec<_> = asked.iter().map(|&own| missing[own].0.as_path()).collect();
        for (index, is_ignored) in asked.into_iter().zip(self.repo.are_ignored(&paths)) {
            if is_ignored {
                reasons[index] = Reason::Ignored;
            }
        }
        reasons
    }

    fn name_all(&self) -> Names<'r> {
        let mut by_lower_case = HashMap::new();
        let mut by_name = HashMap::new();
        for file in self.repo.files().iter().chain(self.repo.left_out()) {
            let path: &Path = file.as_ref();
            for path in path.ancestors().filter_map(path_to_bytes) {
                by_lower_case
                    .entry(text(path).to_lowercase())
                    .or_insert(path);
            }
            if let Some(path) = path_to_bytes(path) {
                let name = path.rsplit(|&byte| byte == b'/').next().unwrap_or(path);
                let known = by_name.entry(name);
                known.and_modify(|only| *only = None).or_insert(Some(path));
            }
        }
        Names {
            by_lower_case,
            by_name,
        }
    }
}

impl Place {
    /// Reads a link in a document as `Targets::of_link` does. Nothing if it is not a
    /// relative path.
    pub fn of_link(document: &FilePath, destination: &str) -> Option<Self> {
        let path = path_of(destination);
        if path.is_empty() || has_scheme(path) {
            return None;
        }
        let path = decode(path);
        // Windows takes a backslash for a slash, as in the name of a server.
        if path.starts_with(b"/") || path.starts_with(b"\\") {
            return None;
        }
        let mut place = Self::folder_of(document)?;
        parts_of(&path).for_each(|part| place.go_to(part));
        Some(place)
    }

    /// Whether this is the path of a file from the top.
    pub fn is(&self, path: &FilePath) -> bool {
        let path = path_to_bytes(path.as_ref()).unwrap_or_default();
        self.above == 0 && self.parts.iter().map(Vec::as_slice).eq(parts_of(path))
    }

    fn folder_of(document: &FilePath) -> Option<Self> {
        let folder = document.as_ref().parent().and_then(path_to_bytes)?;
        Some(Self {
            above: 0,
            parts: parts_of(folder).map(<[u8]>::to_vec).collect(),
        })
    }

    fn go_to(&mut self, part: &[u8]) {
        if part != b".." {
            self.parts.push(part.to_vec());
        } else if self.parts.pop().is_none() {
            self.above += 1;
        }
    }

    /// Writes the path that leads here from a folder that is not above the top, with a
    /// slash at its end unless it is empty.
    fn from(&self, folder: &Self) -> String {
        let pairs = folder.parts.iter().zip(&self.parts);
        let shared = pairs.take_while(|(own, other)| own == other).count();
        // Above the top, the way is through the top.
        let shared = if self.above == 0 { shared } else { 0 };
        let mut path = "../".repeat(folder.parts.len() - shared + self.above);
        for part in &self.parts[shared..] {
            path.push_str(&encode(part));
            path.push('/');
        }
        path
    }
}

impl Names<'_> {
    fn nearest_to(&self, Missing(path): &Missing) -> Reason {
        let path = path_to_bytes(path).unwrap_or_default();
        if let Some(other) = self.by_lower_case.get(&text(path).to_lowercase()) {
            return Reason::OtherCase(text(other));
        }
        let name = path.rsplit(|&byte| byte == b'/').next();
        let same_name = name.and_then(|name| self.by_name.get(name).copied());
        Reason::Absent {
            same_name: same_name
                .flatten()
                .and_then(|path| String::from_utf8(path.to_vec()).ok()),
        }
    }
}

/// Whether Git can be asked about a path. Not if it means something else to the
/// system, such as `C:/x` on Windows.
fn can_ask(path: &Path) -> bool {
    let bytes = path_to_bytes(path).unwrap_or_default();
    let is_name = |part| matches!(part, Component::Normal(name) if name.len() <= LONGEST_NAME);
    (1..=LONGEST_PATH).contains(&bytes.len())
        && !bytes.contains(&0)
        && path.components().all(is_name)
}

impl Missing {
    /// Takes a path from the top that is known to lead to nothing.
    pub fn new(path: &str) -> Self {
        Self(PathBuf::from(path))
    }

    /// The path as text, which is not safe to print.
    pub fn path(&self) -> String {
        path_to_bytes(&self.0).map_or_else(String::new, text)
    }
}

/// The part of a link that is a path, before any heading or query.
fn path_of(destination: &str) -> &str {
    destination.split(['#', '?']).next().unwrap_or_default()
}

/// Finds how to change a relative link for a document in another folder, so that it leads
/// to the same place: how many bytes to remove from its start, and what to write there.
/// All that is after its first folders stays as it is written, which `written` has with
/// Markdown's own escapes. What to write needs none, nor angle brackets.
///
/// A link to only a heading gets the path of the first document. Nothing if there is
/// nothing to change.
pub fn moved(
    destination: &str,
    written: &str,
    from: &FilePath,
    to: &FilePath,
) -> Option<(usize, String)> {
    let mut folder = Place::folder_of(from)?;
    let new_folder = Place::folder_of(to)?;
    let path = path_of(destination);
    if path.is_empty() {
        let name = from.as_ref().file_name().map(Path::new);
        let name = encode(name.and_then(path_to_bytes)?);
        return (!destination.is_empty()).then(|| (0, folder.from(&new_folder) + &name));
    }
    let place = Place::of_link(from, destination)?;
    if folder == new_folder {
        return None;
    }
    let mut shortest = (0, folder.from(&new_folder));
    let mut cut = 0;
    // Folders at the start may not be needed any more, as in `../decisions/ADR-012.md` from
    // `docs/decisions`.
    for part in path.split('/').take(MOST_FOLDERS_CUT) {
        let is_plain = |letter: char| letter.is_alphanumeric() || "-_.~% ".contains(letter);
        let has_slash = path[cut + part.len()..].starts_with('/');
        let name = decode(part);
        let is_folder = has_slash || matches!(&*name, b"." | b"..");
        cut += part.len() + usize::from(has_slash);
        let is_as_written = written.get(..cut) == Some(&destination[..cut]);
        if name.is_empty() || !part.chars().all(is_plain) || !is_folder || !is_as_written {
            break;
        }
        if &*name != b"." {
            folder.go_to(&name);
        }
        let mut start = folder.from(&new_folder);
        if !has_slash {
            start.pop();
            start.extend(start.is_empty().then_some('.'));
        }
        // Without a folder before it, the rest may be a web address or empty.
        let leads_there =
            Place::of_link(to, &format!("{start}{}", &destination[cut..])).as_ref() == Some(&place);
        if leads_there && start.len() + shortest.0 < shortest.1.len() + cut {
            shortest = (cut, start);
        }
    }
    Some(shortest)
}

/// The heading that a link names, in lower case, such as `context-1` for
/// `log.md#Context%2D1`. Nothing for one that asks for the page in another form, as
/// `?plain=1` does, because that has no headings.
pub fn heading_of(destination: &str) -> Option<String> {
    let (path, heading) = destination.split_once('#')?;
    let is_page = !path.contains('?') && !heading.is_empty();
    is_page.then(|| text(&decode(heading)).to_lowercase())
}

/// Writes a link that leads from a document to a file, given its path from the top,
/// and to the same heading as another link. It needs no angle brackets.
pub fn relative(document: &FilePath, path: &str, other: &str) -> String {
    let folder = document.as_ref().parent().and_then(path_to_bytes);
    let folder: Vec<_> = parts_of(folder.unwrap_or_default()).collect();
    let parts: Vec<_> = parts_of(path.as_bytes()).collect();
    let pairs = folder.iter().zip(&parts);
    let shared = pairs.take_while(|(own, other)| own == other).count();
    let up = "../".repeat(folder.len() - shared);
    let heading = match other.split_once('#') {
        Some((_, heading)) if !heading.is_empty() => format!("#{}", encode(&decode(heading))),
        _ => String::new(),
    };
    up + &encode(&parts[shared..].join(&b'/')) + &heading
}

/// For a link that ends in the number of a line, as in `src/a.rs:12`, gives the path
/// before it, and the whole link as GitHub writes it.
pub fn with_line(destination: &str) -> Option<(&str, String)> {
    let (path, line) = path_of(destination).rsplit_once(':')?;
    let is_line = !line.is_empty() && line.bytes().all(|byte| byte.is_ascii_digit());
    is_line.then(|| (path, format!("{}#L{line}", encode(&decode(path)))))
}

/// The parts of a path that name something.
fn parts_of(path: &[u8]) -> impl Iterator<Item = &[u8]> {
    let parts = path.split(|&byte| byte == b'/');
    parts.filter(|part| !matches!(*part, b"" | b"."))
}

fn join(path: &mut Vec<u8>, part: &[u8]) {
    if !path.is_empty() {
        path.push(b'/');
    }
    path.extend(part);
}

fn text(path: &[u8]) -> String {
    String::from_utf8_lossy(path).into_owned()
}

/// Whether text starts with the name of a scheme, such as `https:`, or a drive.
fn has_scheme(path: &str) -> bool {
    let path = path.as_bytes();
    let end = path
        .iter()
        .position(|byte| !(byte.is_ascii_alphanumeric() || b"+-.".contains(byte)));
    path[0].is_ascii_alphabetic() && end.is_some_and(|end| path[end] == b':')
}

/// Decodes `%20` and the like. A `%` that starts no code is left as it is, as in
/// browsers.
fn decode(path: &str) -> Vec<u8> {
    let bytes = path.as_bytes();
    let digit = |index: usize| {
        let digit = char::from(*bytes.get(index)?).to_digit(16)?;
        u8::try_from(digit).ok()
    };
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut next = 0;
    while let Some(&byte) = bytes.get(next) {
        match (byte, digit(next + 1), digit(next + 2)) {
            (b'%', Some(high), Some(low)) => {
                decoded.push(high * 16 + low);
                next += 3;
            }
            _ => {
                decoded.push(byte);
                next += 1;
            }
        }
    }
    decoded
}

/// The opposite of `decode`, for everything that Markdown, a URL or a terminal would
/// take for something else.
fn encode(path: &[u8]) -> String {
    let mut encoded = String::with_capacity(path.len());
    for chunk in path.utf8_chunks() {
        for character in chunk.valid().chars() {
            let is_plain = if character.is_ascii() {
                character.is_ascii_alphanumeric() || "/-._~[]@!$+,;=".contains(character)
            } else {
                !character.is_whitespace() && !is_unsafe(character)
            };
            if is_plain {
                encoded.push(character);
            } else {
                encode_bytes(character.encode_utf8(&mut [0; 4]).as_bytes(), &mut encoded);
            }
        }
        encode_bytes(chunk.invalid(), &mut encoded);
    }
    encoded
}

fn encode_bytes(bytes: &[u8], encoded: &mut String) {
    for byte in bytes {
        encoded.push_str(&format!("%{byte:02X}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILES: [&str; 4] = [
        "README.md",
        "docs/a b.md",
        "docs/100%.md",
        "docs/deep/Notes.md",
    ];

    fn of_link(document: usize, link: &str) -> Option<Target> {
        let folder = tempfile::tempdir().unwrap();
        let repo = Repo::with_files(folder.path(), &FILES);
        Targets::new(&repo).of_link(&repo.files()[document], link)
    }

    fn file(path: &str) -> Option<Target> {
        Some(Target::File(path.to_owned()))
    }

    fn folder(path: &str) -> Option<Target> {
        Some(Target::Folder(path.to_owned()))
    }

    /// A folder of the same name above the top is another one.
    #[test]
    fn a_path_from_above_the_top_shares_no_folder() {
        let document = |path: &str| FilePath::from_the_top(Path::new(path));
        let folder = Place::folder_of(&document("docs/decisions/a.md")).unwrap();
        for (link, expected) in [
            ("x", "../x/"),
            ("../docs/decisions", ""),
            ("../../docs/x", "../../../docs/x/"),
        ] {
            let place = Place::of_link(&document("docs/log.md"), link).unwrap();
            assert_eq!(place.from(&folder), expected, "{link}");
        }
    }

    fn missing(path: &str) -> Option<Target> {
        Some(Target::Missing(Missing::new(path)))
    }

    // Their positions, because the files are in order.
    const README: usize = 0;
    const NOTES: usize = 3;

    /// None of these files is on disk, so this goes only by what Git lists.
    #[test]
    fn a_link_leads_to_what_git_lists() {
        for (document, link, expected) in [
            (README, "docs/a%20b.md", file("docs/a b.md")),
            (README, "./docs/a b.md#x?y", file("docs/a b.md")),
            (README, "docs/a%20b.md?raw=true#x", file("docs/a b.md")),
            // Not a code, so it is only text.
            (README, "docs/100%.md", file("docs/100%.md")),
            (README, "docs/100%25.md", file("docs/100%.md")),
            (README, "docs//deep/./Notes.md", file("docs/deep/Notes.md")),
            (NOTES, "Notes.md", file("docs/deep/Notes.md")),
            (NOTES, "../100%.md", file("docs/100%.md")),
            (NOTES, "../../README.md", file("README.md")),
            (NOTES, "../gone/../100%.md", file("docs/100%.md")),
            (README, "docs", folder("docs")),
            (README, "docs/deep/", folder("docs/deep")),
            (NOTES, "..", folder("docs")),
            (NOTES, "../..", folder("")),
            (README, "docs/notes.md", missing("docs/notes.md")),
            (README, "DOCS/a b.md", missing("DOCS/a b.md")),
            (README, "docs/a%20b.md/x", missing("docs/a b.md/x")),
            (README, "docs%5Ca b.md", missing("docs\\a b.md")),
            (README, "a%3Ab.md", missing("a:b.md")),
            (README, "x%", missing("x%")),
            (README, "x%2", missing("x%2")),
            (README, "x%zz", missing("x%zz")),
            (README, "x%é", missing("x%é")),
        ] {
            assert_eq!(of_link(document, link), expected, "{link}");
        }
    }

    /// E-081.
    #[test]
    fn a_link_out_of_the_repository_is_not_followed() {
        for (document, link) in [
            (README, ".."),
            (README, "../issues"),
            (README, "docs/../../repo/README.md"),
            (NOTES, "../../../x.md"),
            (README, "%2e%2e/x.md"),
        ] {
            assert_eq!(of_link(document, link), Some(Target::Outside), "{link}");
        }
    }

    #[test]
    fn only_relative_paths_are_links_to_files() {
        for link in [
            "",
            "#top",
            "?x",
            "https://example.com/x.md",
            "mailto:me@example.com",
            "C:/x.md",
            "x-y+z.1:x",
            "/README.md",
            "//example.com/x.md",
            "\\\\server\\share\\x.md",
            "%2F%2Fserver/x.md",
            "%5C%5Cserver/x.md",
        ] {
            assert_eq!(of_link(README, link), None, "{link}");
        }
    }

    /// Nothing that a link says may mean another place to the system, or end the
    /// question early.
    #[test]
    fn git_is_not_asked_about_odd_paths() {
        for path in [
            "",
            "a\0b",
            "../x",
            "/x",
            &"a/".repeat(3_000),
            &"a".repeat(300),
        ] {
            assert!(!can_ask(Path::new(path)), "{path:?}");
        }
        assert!(can_ask(Path::new("docs/a b.md")));
        assert_eq!(can_ask(Path::new("C:/x")), !cfg!(windows));
    }

    #[test]
    fn a_missing_path_is_explained_by_the_nearest() {
        let folder = tempfile::tempdir().unwrap();
        let files = ["a/x.md", "b/x.md", "Docs/Notes.md", "docs/É.md"];
        let repo = Repo::with_files(folder.path(), &files);
        let missing = [
            "docs/notes.md",
            "docs",
            "docs/é.md",
            "Notes.md",
            "x.md",
            "a/notes.md",
        ]
        .map(Missing::new);
        let reasons = Targets::new(&repo).explain(&missing.each_ref());
        let other = |path: &str| Reason::OtherCase(path.to_owned());
        let absent = |same_name: Option<&str>| Reason::Absent {
            same_name: same_name.map(str::to_owned),
        };
        let expected = [
            other("Docs/Notes.md"),
            other("Docs"),
            other("docs/É.md"),
            absent(Some("Docs/Notes.md")),
            absent(None),
            absent(None),
        ];
        assert_eq!(reasons, expected);
    }
}
