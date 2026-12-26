//! Finds the Git repository being checked, lists its files, and reads and changes
//! them safely.

mod asked;
mod changed;
mod hook;
mod names;
mod planned;
mod write;

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf, Prefix};
use std::process::{Command, Output, Stdio};
use std::thread;

use crate::text::{mebibytes, printable};
use crate::tokens;

use planned::Planned;

pub use asked::Asked;
pub use hook::{Hook, HookPlace};
pub use write::Change;

/// The largest file that is read, in bytes, to bound the memory used (E-003).
const MAX_SIZE: u64 = 10 << 20;
/// The longest target that Linux or Git for Windows allows for a symlink, in
/// bytes. Only a file this small can stand in for one.
const MAX_TARGET: u64 = 4_096;

/// Bounds the work for a long chain of links that Git checked out as text files.
const MAX_LINKS: usize = 40;

/// The working tree of a Git repository, with its files as they were listed
/// when it was opened.
#[derive(Clone)]
pub struct Repo {
    /// Always canonical. On Windows, canonical paths have a `\\?\` prefix that
    /// Git's paths lack, so the two kinds must not be compared.
    root: PathBuf,
    files: Vec<FilePath>,
    /// Those of `files` that Git does not track.
    untracked: Vec<FilePath>,
    /// Paths that Git tracks as symlinks, with the objects that hold their
    /// targets. There are several only during a merge conflict.
    links: HashMap<PathBuf, Vec<String>>,
    /// Paths that Git tracks, but where there is no file on disk.
    deleted: HashSet<PathBuf>,
    /// Those of them that a sparse checkout left out.
    left_out: Vec<FilePath>,
    /// The folders of submodules and other nested repositories.
    nested: Vec<PathBuf>,
    warnings: Vec<String>,
    /// Contents that take the place of those on disk.
    planned: Planned,
}

/// The path of a file from the top of the repository, with forward slashes on
/// every platform. Displays as text that is safe to print.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FilePath(PathBuf);

/// Why no repository could be opened. Displays as the problem and the next step.
#[derive(Debug)]
pub enum DiscoverError {
    GitNotFound,
    NotARepository,
    NoWorkingTree,
    /// Any other failure, with Git's explanation.
    Git(String),
    Io(&'static str, io::Error),
}

/// Why a file could not be read.
#[derive(Debug)]
pub enum ReadError {
    /// Nothing exists at the path.
    Missing,
    /// A symlink in the path leads to something that does not exist.
    BrokenLink,
    /// The path leads out of the repository, so it was not read.
    Outside,
    Folder,
    /// Something else that has no fixed contents, such as a named pipe.
    NotAFile,
    /// The file has more than `MAX_SIZE` bytes, so it was not read. Its start
    /// still shows whether it is binary.
    TooLarge {
        bytes: u64,
        is_binary: bool,
    },
    Io(io::Error),
}

/// What a path leads to, as its own path from the top.
enum Place {
    File(PathBuf),
    Folder(PathBuf),
}

impl Repo {
    /// Opens the repository that contains the current folder.
    pub fn discover() -> Result<Self, DiscoverError> {
        let mut repo = Self::at(&top_level()?)
            .map_err(|error| DiscoverError::Io("open the top folder of this repository", error))?;
        let tracked = ls_files(&["--stage", "-t"])?;
        let untracked = ls_files(&["--others", "--exclude-standard"])?;
        repo.add_files(&tracked.stdout, &untracked.stdout);
        repo.add_warnings(&[tracked.stderr, untracked.stderr]);
        Ok(repo)
    }

    fn at(root: &Path) -> io::Result<Self> {
        Ok(Self {
            root: root.canonicalize()?,
            files: Vec::new(),
            untracked: Vec::new(),
            links: HashMap::new(),
            deleted: HashSet::new(),
            left_out: Vec::new(),
            nested: Vec::new(),
            warnings: Vec::new(),
            planned: Planned::default(),
        })
    }

    /// A repository with these files, for the unit tests of other modules.
    #[cfg(test)]
    pub fn with_files(root: &Path, files: &[&str]) -> Self {
        let mut repo = Self::at(root).unwrap();
        repo.add_files(b"", files.join("\0").as_bytes());
        repo
    }

    /// Every file on disk that Git tracks, or that is untracked and not
    /// ignored, in order and without duplicates. Symlinks are included, even
    /// broken ones. Files in submodules and other nested repositories are not.
    pub fn files(&self) -> &[FilePath] {
        &self.files
    }

    /// The path to call a file by, given one that Git lists and the real file that it leads
    /// to: that of the file itself, unless Git lists only symlinks to it.
    pub fn own_path<'p>(&self, listed: &'p FilePath, real: &'p FilePath) -> &'p FilePath {
        if self.files.binary_search(real).is_ok() {
            real
        } else {
            listed
        }
    }

    /// Whether a path is that of a file on disk that Git tracks, so that everybody has it.
    pub fn is_tracked(&self, path: &FilePath) -> bool {
        self.files.binary_search(path).is_ok() && !self.untracked.contains(path)
    }

    /// Whether the current folder is one below the top, so that a path from the top would
    /// mean something else there.
    pub fn is_seen_from_below(&self) -> bool {
        let current = std::env::current_dir().and_then(|own| own.canonicalize());
        current.is_ok_and(|own| own != self.root)
    }

    /// Files that Git tracks and a sparse checkout left out, in no order. They are
    /// not on disk and `files` does not have them, but they were not deleted.
    pub fn left_out(&self) -> &[FilePath] {
        &self.left_out
    }

    /// The folders of submodules, even if they are not here, and of other nested
    /// repositories, in no order.
    pub fn nested(&self) -> &[PathBuf] {
        &self.nested
    }

    /// Whether a submodule or nested repository is on disk, and not only an empty
    /// folder or nothing, as a submodule is until somebody checks it out.
    pub fn is_checked_out(&self, nested: &Path) -> bool {
        !is_on_network(nested)
            && self
                .root
                .join(nested)
                .join(".git")
                .symlink_metadata()
                .is_ok()
    }

    /// The submodule or other nested repository that a path leads into, given like
    /// those for `read`. Nothing needs to be there, so this also finds one that is
    /// not checked out.
    pub fn nested_around(&self, path: impl AsRef<Path>) -> Option<&Path> {
        if self.nested.is_empty() {
            return None;
        }
        let path = path.as_ref();
        let (part, folder) = path.ancestors().skip(1).find_map(|part| {
            let folder = self.locate_folder(part).ok()?;
            Some((part, folder?))
        })?;
        let real = folder.as_ref().join(path.strip_prefix(part).ok()?);
        let mut nested = self.nested.iter().map(PathBuf::as_path);
        nested.find(|own| real.parent().is_some_and(|parent| parent.starts_with(own)))
    }

    /// Paths that Git tracks, but where there is no file on disk, in no order: files
    /// that were deleted or left out, submodules, and files that became folders.
    pub fn absent(&self) -> impl Iterator<Item = &Path> {
        self.deleted.iter().map(PathBuf::as_path)
    }

    /// What Git said while it listed the files, although it did not fail. Each
    /// line is given once, and is safe to print.
    pub fn git_warnings(&self) -> &[String] {
        &self.warnings
    }

    /// Takes in what each command printed on stderr.
    fn add_warnings(&mut self, messages: &[Vec<u8>]) {
        let mut known = HashSet::new();
        for message in messages {
            for line in lines(&String::from_utf8_lossy(message)) {
                if known.insert(line.clone()) {
                    self.warnings.push(line);
                }
            }
        }
    }

    /// Takes in what Git lists as tracked, with `--stage -t`, and as untracked.
    fn add_files(&mut self, tracked: &[u8], untracked: &[u8]) {
        let mut files = Vec::new();
        for record in records(tracked) {
            // Each record is "<tag> <mode> <object> <stage>\t<path>".
            let mut parts = record.splitn(2, |&byte| byte == b'\t');
            let entry = String::from_utf8_lossy(parts.next().unwrap_or_default());
            let mut entry = entry.rsplit(' ').skip(1);
            let object = entry.next().unwrap_or_default();
            let mode = entry.next().unwrap_or_default();
            let is_skipped = entry.next() == Some("S");
            let Some(path) = parts.next().and_then(path_from_bytes) else {
                continue;
            };
            let is_submodule = mode == "160000";
            if is_submodule {
                self.nested.push(path.clone());
            }
            // This leaves out submodules too, because they are folders.
            if !self.is_on_disk(&path) {
                if is_skipped && !is_submodule {
                    self.left_out.push(FilePath(path.clone()));
                }
                self.deleted.insert(path);
                continue;
            }
            if mode == "120000" {
                let objects = self.links.entry(path.clone()).or_default();
                objects.push(object.to_owned());
            }
            files.push(FilePath(path));
        }
        for path in records(untracked) {
            // Git lists a nested repository as a folder, without its files.
            match path.strip_suffix(b"/") {
                Some(folder) => self.nested.extend(path_from_bytes(folder)),
                None => self.untracked.extend(path_from_bytes(path).map(FilePath)),
            }
        }
        files.extend_from_slice(&self.untracked);
        // Each list from Git is nearly in this order already.
        files.sort();
        files.dedup();
        self.files = files;
    }

    /// Whether a tracked file still exists, and has not become a folder. A file
    /// that cannot be examined counts, so that reading it reports the reason.
    fn is_on_disk(&self, path: &Path) -> bool {
        if is_on_network(path) {
            return false;
        }
        match self.root.join(path).symlink_metadata() {
            Ok(kind) => !kind.is_dir(),
            Err(error) => !is_absent(&error),
        }
    }

    /// Reads a file, given its path from the top of the repository. Symlinks
    /// are followed only while they stay inside the repository. This includes
    /// links that Git checked out as text files holding the target (E-008).
    /// Files over 10 MiB are refused.
    pub fn read(&self, path: impl AsRef<Path>) -> Result<Vec<u8>, ReadError> {
        self.locate_and_read(path).map(|(_, contents)| contents)
    }

    /// Reads a file, and gives the path that `locate` does.
    pub fn locate_and_read(
        &self,
        path: impl AsRef<Path>,
    ) -> Result<(FilePath, Vec<u8>), ReadError> {
        let located = self.locate(path)?;
        if let Some(contents) = self.planned.get(&located) {
            let contents = read_bounded(contents, contents.len() as u64)?;
            return Ok((located, contents));
        }
        let file = File::open(self.root.join(&located)).map_err(ReadError::Io)?;
        let size = file.metadata().map_err(ReadError::Io)?.len();
        Ok((located, read_bounded(file, size)?))
    }

    /// The size in bytes of the file that `read` would read.
    pub fn size(&self, path: impl AsRef<Path>) -> Result<u64, ReadError> {
        let located = self.locate(path)?;
        if let Some(contents) = self.planned.get(&located) {
            return Ok(contents.len() as u64);
        }
        let metadata = fs::metadata(self.root.join(located)).map_err(ReadError::Io)?;
        Ok(metadata.len())
    }

    /// Finds the file that `read` would read, after following symlinks. Paths
    /// that lead to one file give the same answer, except in a loop of links that
    /// Git checked out as text files, if somebody has edited one of them.
    pub fn locate(&self, path: impl AsRef<Path>) -> Result<FilePath, ReadError> {
        match self.follow(path.as_ref())? {
            Place::File(file) => Ok(FilePath::from_the_top(&file)),
            Place::Folder(_) => Err(ReadError::Folder),
        }
    }

    /// Finds the folder that a path leads to, after following symlinks in the same
    /// way. Nothing if it is not a folder.
    pub fn locate_folder(&self, path: impl AsRef<Path>) -> Result<Option<FilePath>, ReadError> {
        Ok(match self.follow(path.as_ref())? {
            Place::Folder(folder) => Some(FilePath::from_the_top(&folder)),
            Place::File(_) => None,
        })
    }

    /// Follows any symlinks, including those checked out as text files.
    fn follow(&self, path: &Path) -> Result<Place, ReadError> {
        let mut file = match self.resolve(path)? {
            Place::File(file) => file,
            folder => return Ok(folder),
        };
        let mut followed = HashSet::new();
        // Real symlinks are resolved by now, so if Git tracks this file as one,
        // it is a stand-in, or somebody has replaced the link with a file.
        while let Some(objects) = self.links.get(&file) {
            let mut contents = Vec::new();
            File::open(self.root.join(&file))
                .and_then(|file| file.take(MAX_TARGET + 1).read_to_end(&mut contents))
                .map_err(ReadError::Io)?;
            if contents.len() as u64 > MAX_TARGET {
                break;
            }
            let Some(target) = path_from_bytes(&contents) else {
                break;
            };
            let target = file.parent().unwrap_or(Path::new("")).join(target);
            followed.insert(file.clone());
            let next = match self.resolve(&target) {
                Ok(Place::File(next)) => {
                    if followed.len() <= MAX_LINKS && !followed.contains(&next) {
                        file = next;
                        continue;
                    }
                    let reason = "too many levels of symbolic links";
                    Err(ReadError::Io(io::Error::other(reason)))
                }
                Err(ReadError::Missing) => Err(ReadError::BrokenLink),
                other => other,
            };
            // If this leads to no file, only one that still matches what Git
            // recorded is a link. Anything else is the file's own text.
            if objects.iter().any(|object| holds(object, &contents)) {
                return next;
            }
            break;
        }
        Ok(Place::File(file))
    }

    /// Whether Git ignores each of these paths, given like those for `read`, that
    /// `files` does not have. As for Git, a tracked file is not ignored. If Git
    /// cannot say, none is.
    pub fn are_ignored(&self, paths: &[&Path]) -> Vec<bool> {
        let questions: Vec<_> = paths
            .iter()
            .map(|path| {
                let path = self.locate_absent(path)?;
                // Takes the rest as a path from the top, whatever is in it and
                // whatever the current folder is.
                let mut question = b":(top)".to_vec();
                question.extend(path_to_bytes(&path)?);
                Some(question)
            })
            .collect();
        let mut input = Vec::new();
        for question in questions.iter().flatten() {
            input.extend(question);
            input.push(0);
        }
        let answer = if input.is_empty() {
            None
        } else {
            check_ignore(input)
        };
        let answer = answer.unwrap_or_default();
        // Git repeats the question for each path that it ignores.
        let ignored: HashSet<&[u8]> = records(&answer).collect();
        let is_ignored = |question: &Vec<u8>| ignored.contains(question.as_slice());
        questions
            .iter()
            .map(|question| question.as_ref().is_some_and(is_ignored))
            .collect()
    }

    /// Where a file that Git does not list is, or would be, as a path from the top,
    /// after following the symlinks to its folder. Git stops at a path that goes
    /// through one. Nothing if Git tracks the file, or it would be outside.
    fn locate_absent(&self, path: &Path) -> Option<PathBuf> {
        let exists = |part: &&Path| fs::metadata(self.root.join(part)).is_ok();
        let folder = path.ancestors().find(exists)?;
        let rest = path.strip_prefix(folder).ok()?;
        if !rest
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
        {
            return None;
        }
        // Git also stops at a path that goes through a broken link.
        let mut parts = rest.iter();
        let next = self
            .root
            .join(folder)
            .join(parts.next().unwrap_or_default());
        if parts.next().is_some() && next.symlink_metadata().is_ok() {
            return None;
        }
        let folder = self.root.join(folder).canonicalize().ok()?;
        let absent = folder.strip_prefix(&self.root).ok()?.join(rest);
        (!self.deleted.contains(&absent)).then(|| FilePath::from_the_top(&absent).0)
    }

    /// Follows any real symlinks.
    fn resolve(&self, path: &Path) -> Result<Place, ReadError> {
        if is_on_network(path) {
            return Err(ReadError::Outside);
        }
        let target = match self.root.join(path).canonicalize() {
            Ok(target) => target,
            Err(error) if is_absent(&error) => {
                let planned = self.find_planned(path).map(Place::File);
                return planned.ok_or_else(|| self.explain_absence(path));
            }
            Err(error) => return Err(ReadError::Io(error)),
        };
        let Ok(from_the_top) = target.strip_prefix(&self.root) else {
            return Err(ReadError::Outside);
        };
        // Checked before opening, because opening a named pipe can wait forever.
        let kind = fs::metadata(&target).map_err(ReadError::Io)?;
        if kind.is_dir() {
            return Ok(Place::Folder(from_the_top.to_owned()));
        }
        if !kind.is_file() {
            return Err(ReadError::NotAFile);
        }
        Ok(Place::File(from_the_top.to_owned()))
    }

    /// Finds out why nothing is at a path, from the longest part of it that
    /// exists. Only that part is made canonical, which is slow in deep folders.
    fn explain_absence(&self, path: &Path) -> ReadError {
        let mut reason = ReadError::Missing;
        for part in path.ancestors() {
            let part = self.root.join(part);
            if fs::metadata(&part).is_ok() {
                return match part.canonicalize() {
                    Ok(target) if target.starts_with(&self.root) => reason,
                    _ => ReadError::Outside,
                };
            }
            reason = match part.symlink_metadata() {
                Ok(_) => ReadError::BrokenLink,
                Err(_) => ReadError::Missing,
            };
        }
        ReadError::Outside
    }
}

impl ReadError {
    /// The reason, starting with "it", and the next step. Safe to print.
    pub fn explain(&self) -> (String, &'static str) {
        let (reason, next_step) = match self {
            Self::Missing => ("it does not exist", "Create it."),
            Self::BrokenLink => (
                "it is a symlink to something that does not exist",
                "Correct the link or remove it.",
            ),
            Self::Outside => (
                "it is a symlink that leads out of the repository, which Loadline never follows",
                "Replace it with a file, or link to a file inside the repository.",
            ),
            Self::Folder => ("it is a folder", "Replace it with a file or remove it."),
            Self::NotAFile => (
                "it is not a regular file",
                "Replace it with a file or remove it.",
            ),
            Self::TooLarge { bytes, .. } => {
                let (size, most) = (mebibytes(*bytes), MAX_SIZE >> 20);
                let reason = format!("it is {size}, and Loadline reads no file over {most} MiB");
                return (reason, "Shorten it.");
            }
            Self::Io(error) => {
                let reason = printable(&error.to_string());
                return (reason, "Check the file and its permissions.");
            }
        };
        (reason.to_owned(), next_step)
    }
}

impl FilePath {
    /// Takes a path from the top that the file system gave or that was put
    /// together, which has backslashes on Windows.
    pub fn from_the_top(path: &Path) -> Self {
        let mut slashed = OsString::with_capacity(path.as_os_str().len());
        for part in path.iter() {
            if !slashed.is_empty() {
                slashed.push("/");
            }
            slashed.push(part);
        }
        Self(PathBuf::from(slashed))
    }
}

impl FilePath {
    /// Whether the name ends as those of Markdown files do.
    pub fn is_markdown(&self) -> bool {
        let extension = self.0.extension();
        extension.is_some_and(|extension| {
            ["md", "markdown"]
                .iter()
                .any(|markdown| extension.eq_ignore_ascii_case(markdown))
        })
    }

    /// The path as it is, for a program to use. It is not safe to print. Bytes
    /// that are not Unicode are replaced.
    pub fn exact(&self) -> Cow<'_, str> {
        self.0.to_string_lossy()
    }
}

impl AsRef<Path> for FilePath {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl fmt::Display for FilePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&printable(&self.exact()))
    }
}

/// Reads a file that said it has this size. Believing it only saves work, because
/// a file may grow while it is being read.
fn read_bounded(file: impl Read, size: u64) -> Result<Vec<u8>, ReadError> {
    let most = if size > MAX_SIZE {
        tokens::BINARY_SAMPLE as u64
    } else {
        MAX_SIZE + 1
    };
    let mut contents = Vec::new();
    let read = file.take(most).read_to_end(&mut contents);
    read.map_err(ReadError::Io)?;
    let bytes = size.max(contents.len() as u64);
    if bytes > MAX_SIZE {
        return Err(ReadError::TooLarge {
            bytes,
            is_binary: tokens::is_binary(&contents),
        });
    }
    Ok(contents)
}

/// Whether an error means that nothing is there, including a path that treats
/// a file as a folder.
fn is_absent(error: &io::Error) -> bool {
    match error.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => true,
        // Git can track names that Windows does not allow, such as `a:b`.
        io::ErrorKind::InvalidFilename => cfg!(windows),
        _ => false,
    }
}

/// Whether a path names a Windows server or device, such as `//server/share`.
/// Even asking whether one exists would contact it.
fn is_on_network(path: &Path) -> bool {
    match path.components().next() {
        Some(Component::Prefix(prefix)) => {
            !matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
        }
        _ => false,
    }
}

/// Asks Git for the top of the working tree that contains the current folder.
fn top_level() -> Result<PathBuf, DiscoverError> {
    let output = run_git(&["rev-parse", "--is-inside-work-tree", "--show-toplevel"])?;

    // Git answers the first question even when it then fails on the second.
    let mut answers = output.stdout.splitn(2, |&byte| byte == b'\n');
    let inside_work_tree = answers.next().unwrap_or_default().trim_ascii();
    let top_level = answers.next().unwrap_or_default();

    if output.status.success() {
        return path_from_git(top_level);
    }
    if inside_work_tree == b"false" {
        return Err(DiscoverError::NoWorkingTree);
    }
    let message = String::from_utf8_lossy(&output.stderr);
    // Git says "(or any of the parent directories)" only when it found nothing.
    // Without that, it found something broken, and its own words matter.
    if message.contains("fatal: not a git repository (or any") {
        return Err(DiscoverError::NotARepository);
    }
    Err(failure(&output))
}

/// Lists files from the whole repository, as paths from the top that each end
/// with a zero byte.
///
/// It runs in the current folder, like `top_level`, because variables such as
/// GIT_WORK_TREE may hold paths relative to it.
fn ls_files(selection: &[&str]) -> Result<Output, DiscoverError> {
    let from_the_top = ["-z", "--full-name", "--", ":/"];
    let output = run_git(&[&["ls-files"], selection, &from_the_top].concat())?;
    if output.status.success() {
        Ok(output)
    } else {
        Err(failure(&output))
    }
}

/// Splits what Git prints with `-z`.
fn records(output: &[u8]) -> impl Iterator<Item = &[u8]> {
    output
        .split(|&byte| byte == 0)
        .filter(|record| !record.is_empty())
}

/// Whether a Git object holds exactly these contents. If Git cannot say, it is
/// assumed to, so that a doubtful symlink is reported rather than measured.
fn holds(object: &str, contents: &[u8]) -> bool {
    let child = git()
        .args(["cat-file", "blob", object])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut child) = child else {
        return true;
    };
    // The object may be huge, so no more is read than shows a difference.
    let mut held = Vec::new();
    let read = child.stdout.take().map(|stdout| {
        let most = contents.len() as u64 + 1;
        stdout.take(most).read_to_end(&mut held)
    });
    if held.len() > contents.len() {
        // Git has more to write, but nobody is reading.
        let _ = child.kill();
        let _ = child.wait();
        return false;
    }
    match (read, child.wait()) {
        (Some(Ok(_)), Ok(status)) if status.success() => held == contents,
        _ => true,
    }
}

/// Gives Git these paths, each ended with a zero byte, and returns those that it
/// ignores in the same form. Nothing if Git fails.
fn check_ignore(paths: Vec<u8>) -> Option<Vec<u8>> {
    // With the index, Git would compare each path with every file in it, and stop
    // at the first path that is in a submodule.
    let mut child = git()
        .args(["check-ignore", "--no-index", "-z", "--stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdin = child.stdin.take()?;
    // Git answers while it reads. If nobody took the answers until all paths were
    // written, both sides could wait for ever.
    let output = thread::scope(|scope| {
        // This fails only if Git has stopped, and then its exit code says so.
        scope.spawn(move || stdin.write_all(&paths));
        child.wait_with_output()
    });
    let output = output.ok()?;
    // 1 means that it ignores none of them.
    matches!(output.status.code(), Some(0 | 1)).then_some(output.stdout)
}

/// The lines of a message from Git that are not empty, safe to print.
fn lines(message: &str) -> impl Iterator<Item = String> {
    let lines = message.lines().map(str::trim);
    lines.filter(|line| !line.is_empty()).map(printable)
}

fn run_git(args: &[&str]) -> Result<Output, DiscoverError> {
    git()
        .args(args)
        .output()
        .map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => DiscoverError::GitNotFound,
            _ => DiscoverError::Io("run Git", error),
        })
}

/// Git's own explanation of why a command failed.
fn failure(output: &Output) -> DiscoverError {
    let message = String::from_utf8_lossy(&output.stderr);
    DiscoverError::Git(if message.trim().is_empty() {
        format!("Git stopped without a message ({})", output.status)
    } else {
        message.into_owned()
    })
}

/// The installed `git`, set up to work on the repository of the current folder.
/// It closes every way we know of for the commands in this file, which only list
/// and read, to run a program chosen by the repository's config or hooks (E-018).
/// Other commands may have more. One that compares files on disk also needs
/// `without_filters` in `changed.rs`. Every Git command must start here.
fn git() -> Command {
    let mut command = git_with_its_hooks();
    // No hook is needed. On Windows this path could be a real folder, so there
    // hooks rely on the settings in the other function.
    if cfg!(unix) {
        command.args(["-c", "core.hooksPath=/dev/null"]);
    }
    command
}

/// The same, except that Git knows where its hooks are, and could run them. This is only
/// for `config` and `rev-parse`, which run none, to find out where that is.
fn git_with_its_hooks() -> Command {
    let mut command = Command::new("git");
    // Git asks this program which files have changed.
    command.args(["-c", "core.fsmonitor=false"]);
    // In a partial clone, Git fetches objects it lacks, and the config can name
    // programs for that, such as `remote.<name>.uploadpack`. This stops it, but
    // Git 2.44.0 and other old versions ignore it. The rest is for them.
    command.env("GIT_NO_LAZY_FETCH", "1");
    // Allows no protocol but this one. A real word would not do: Git looks for a
    // command named after the protocol, and the config could define it as an
    // alias. In those versions, an alias cannot contain this character.
    command.env("GIT_ALLOW_PROTOCOL", "!");
    // The protocols do not cover a bundle, which Git would download or copy and
    // then unpack, running a hook. An empty value means no bundle.
    command.args(["-c", "fetch.bundleURI="]);
    // These change what a path given to Git means. The first would turn the `:/`
    // in `ls_files` into the name of a file.
    for name in ["LITERAL", "GLOB", "NOGLOB", "ICASE"] {
        command.env_remove(format!("GIT_{name}_PATHSPECS"));
    }
    // Names a file that `git config` alone reads, in place of the config that every
    // other command uses.
    command.env_remove("GIT_CONFIG");
    // Hints are advice for people who use Git by hand, in several lines that would
    // each look like a warning. Git before 2.46 does not know this.
    command.env("GIT_ADVICE", "0");
    // Messages are recognised by their English text.
    command.env("LC_ALL", "C");
    // Git hooks run with GIT_DIR set. On its own, it makes Git treat the current
    // folder as the top of the working tree, which is wrong in a subfolder. With
    // GIT_WORK_TREE, someone has chosen both, so Git should respect them.
    // GIT_INDEX_FILE goes with them: hooks may get a temporary index that lacks
    // some tracked files, or belongs to another repository (D-012).
    if std::env::var_os("GIT_WORK_TREE").is_none() {
        for name in ["GIT_DIR", "GIT_COMMON_DIR", "GIT_INDEX_FILE"] {
            command.env_remove(name);
        }
    }
    command
}

/// Reads one path printed by Git and ended with a new line. Only that new line
/// is removed, because a folder name may end with one too.
fn path_from_git(line: &[u8]) -> Result<PathBuf, DiscoverError> {
    let path = line.strip_suffix(b"\n").unwrap_or(line);
    path_from_bytes(path).ok_or_else(|| {
        DiscoverError::Git(format!(
            "the path of this repository is not valid Unicode: {}",
            String::from_utf8_lossy(path)
        ))
    })
}

/// Turns the bytes that Git uses for a path into a path. Unix allows any bytes.
#[cfg(unix)]
pub fn path_from_bytes(path: &[u8]) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    Some(PathBuf::from(std::ffi::OsStr::from_bytes(path)))
}

/// Turns the bytes that Git uses for a path into a path. They are UTF-8,
/// whatever the code page, and no file here can have a name that is not.
#[cfg(not(unix))]
pub fn path_from_bytes(path: &[u8]) -> Option<PathBuf> {
    std::str::from_utf8(path).ok().map(PathBuf::from)
}

/// The opposite of `path_from_bytes`.
#[cfg(unix)]
pub fn path_to_bytes(path: &Path) -> Option<&[u8]> {
    use std::os::unix::ffi::OsStrExt;
    Some(path.as_os_str().as_bytes())
}

/// The opposite of `path_from_bytes`.
#[cfg(not(unix))]
pub fn path_to_bytes(path: &Path) -> Option<&[u8]> {
    path.to_str().map(str::as_bytes)
}

impl fmt::Display for DiscoverError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::GitNotFound => f.write_str(
                "could not find Git. Install it from https://git-scm.com, or add it to \
                 your PATH, then try again.",
            ),
            Self::NotARepository => f.write_str(
                "this folder is not in a Git repository. Change to a folder inside the \
                 repository you want to check, or run `git init` to create one here.",
            ),
            Self::NoWorkingTree => f.write_str(
                "this is a bare repository or the inside of a .git folder, so there are no \
                 files to check. Change to a normal clone, or to a folder made with \
                 `git worktree add`.",
            ),
            Self::Git(message) => {
                f.write_str(
                    "Git could not open this repository. Fix what Git reports here, then try again:",
                )?;
                for line in lines(message) {
                    write!(f, "\n  {line}")?;
                }
                Ok(())
            }
            Self::Io(action, error) => write!(
                f,
                "could not {action}: {}. Check that it exists and that you have permission to \
                 use it, then try again.",
                printable(&error.to_string())
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder with a repository at `repo`, and `outside.md` next to it.
    fn sandbox() -> (tempfile::TempDir, Repo) {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("repo");
        fs::create_dir_all(root.join("docs")).unwrap();
        fs::write(root.join("docs/a file.md"), "inside").unwrap();
        fs::write(folder.path().join("outside.md"), "outside").unwrap();
        let repo = Repo::at(&root).unwrap();
        (folder, repo)
    }

    #[test]
    fn lists_each_file_on_disk_once_and_in_order() {
        let (_folder, mut repo) = sandbox();
        for folder in ["module", "folder"] {
            fs::create_dir(repo.root.join(folder)).unwrap();
        }
        fs::write(repo.root.join("both.md"), "").unwrap();
        repo.add_files(
            b"100644 a1 0\tgone.md\0\
              100644 a2 1\tboth.md\0\
              100644 a3 2\tboth.md\0\
              100644 a4 3\tboth.md\0\
              100644 a5 0\tfolder\0\
              160000 a6 0\tmodule\0",
            b"new.md\0nested/\0docs/a file.md\0a\tb\0",
        );
        let files: Vec<_> = repo.files().iter().map(FilePath::to_string).collect();
        assert_eq!(files, [r"a\tb", "both.md", "docs/a file.md", "new.md"]);
    }

    /// E-067. A file that somebody deleted is not one of them, even in a sparse
    /// checkout.
    #[test]
    fn knows_what_a_sparse_checkout_left_out() {
        let (_folder, mut repo) = sandbox();
        repo.add_files(
            b"H 100644 a1 0\tgone.md\0\
              S 100644 a2 0\tleft/a b.md\0\
              S 100644 a3 0\tdocs/a file.md\0\
              S 160000 a4 0\tmodule\0",
            b"",
        );
        let shown = |paths: &[FilePath]| paths.iter().map(FilePath::to_string).collect::<Vec<_>>();
        assert_eq!(shown(repo.left_out()), ["left/a b.md"]);
        assert_eq!(shown(repo.files()), ["docs/a file.md"]);
    }

    /// E-031. Git runs twice, and may say the same each time.
    #[test]
    fn each_line_of_a_git_warning_is_given_once() {
        let (_folder, mut repo) = sandbox();
        repo.add_warnings(&[
            b"warning: b\nwarning: a\nwarning: b\n".to_vec(),
            b"warning: a\r\n\nwarning: c\x1b\n".to_vec(),
        ]);
        let expected = ["warning: b", "warning: a", r"warning: c\u{1b}"];
        assert_eq!(repo.git_warnings(), expected);
    }

    #[test]
    fn reads_paths_with_forward_slashes() {
        let (_folder, repo) = sandbox();
        assert_eq!(repo.read("docs/a file.md").unwrap(), b"inside");
        assert_eq!(repo.read("docs/../docs/a file.md").unwrap(), b"inside");
    }

    #[test]
    fn locates_a_file_by_its_path_from_the_top() {
        let (_folder, repo) = sandbox();
        let absolute = repo.root.join("docs/a file.md");
        for path in ["docs/a file.md", "./docs/../docs/a file.md"] {
            assert_eq!(repo.locate(path).unwrap().to_string(), "docs/a file.md");
        }
        assert_eq!(repo.locate(absolute).unwrap().to_string(), "docs/a file.md");
        assert!(matches!(repo.locate("no.md"), Err(ReadError::Missing)));
    }

    #[test]
    fn tells_apart_missing_files_and_folders() {
        let (_folder, repo) = sandbox();
        assert!(matches!(repo.read("no.md"), Err(ReadError::Missing)));
        assert!(matches!(repo.read("no/no.md"), Err(ReadError::Missing)));
        assert!(matches!(
            repo.read("docs/a file.md/no.md"),
            Err(ReadError::Missing)
        ));
        assert!(matches!(repo.read("docs"), Err(ReadError::Folder)));
    }

    #[test]
    fn refuses_paths_that_lead_outside() {
        let (folder, repo) = sandbox();
        let absolute = folder.path().join("outside.md");
        assert!(matches!(repo.read(absolute), Err(ReadError::Outside)));
        assert!(matches!(
            repo.read("../outside.md"),
            Err(ReadError::Outside)
        ));
        assert!(matches!(repo.read("../no.md"), Err(ReadError::Outside)));
    }

    /// E-003. Reading any of these to its end would never finish.
    #[test]
    fn no_more_is_read_than_the_most_allowed() {
        for size in [0, MAX_SIZE, u64::MAX] {
            let result = read_bounded(io::repeat(b'x'), size);
            let Err(ReadError::TooLarge { bytes, is_binary }) = result else {
                panic!("{size}");
            };
            assert_eq!(bytes, size.max(MAX_SIZE + 1));
            assert!(!is_binary);
        }
        let most = read_bounded(io::repeat(b'x').take(MAX_SIZE), 0).unwrap();
        assert_eq!(most.len() as u64, MAX_SIZE);
    }

    /// Making every folder in the path canonical would take minutes here. Unix
    /// only, because Windows may refuse to create paths over 260 characters.
    #[cfg(unix)]
    #[test]
    fn missing_files_in_deep_folders_are_explained_quickly() {
        let (_folder, repo) = sandbox();
        // macOS allows about 1,000 characters.
        let deep = "d/".repeat(400);
        fs::create_dir_all(repo.root.join(&deep)).unwrap();
        let started = std::time::Instant::now();
        for number in 0..200 {
            let path = format!("{deep}gone-{number}.md");
            assert!(matches!(repo.locate(path), Err(ReadError::Missing)));
        }
        assert!(started.elapsed().as_secs() < 30);
    }

    /// The server must not be contacted, and only Windows has such paths.
    #[cfg(windows)]
    #[test]
    fn refuses_network_paths_without_looking_them_up() {
        let (_folder, repo) = sandbox();
        for path in [
            r"\\server.invalid\share\a.md",
            "//server.invalid/share/a.md",
        ] {
            assert!(matches!(repo.read(path), Err(ReadError::Outside)));
            assert!(!repo.is_on_disk(Path::new(path)));
        }
    }

    // Creating symlinks on Windows needs a privilege that a user may not have.
    #[cfg(unix)]
    #[test]
    fn checks_symlinks_in_every_part_of_a_path() {
        use std::os::unix::fs::symlink;

        let (folder, repo) = sandbox();
        symlink("docs", repo.root.join("inside")).unwrap();
        symlink("gone", repo.root.join("broken")).unwrap();
        symlink(folder.path(), repo.root.join("out")).unwrap();

        assert_eq!(repo.read("inside/a file.md").unwrap(), b"inside");
        assert!(matches!(repo.read("inside/no.md"), Err(ReadError::Missing)));
        assert!(matches!(
            repo.read("broken/a.md"),
            Err(ReadError::BrokenLink)
        ));
        assert!(matches!(
            repo.read("out/outside.md"),
            Err(ReadError::Outside)
        ));
        assert!(matches!(repo.read("out/no.md"), Err(ReadError::Outside)));
        assert!(matches!(repo.read("out"), Err(ReadError::Outside)));

        // What decides is where the last folder that exists is.
        symlink("gone", folder.path().join("broken")).unwrap();
        for path in ["out/broken", "out/broken/a.md", "out/repo/../no.md"] {
            assert!(matches!(repo.read(path), Err(ReadError::Outside)));
        }
        assert!(matches!(
            repo.read("out/repo/no.md"),
            Err(ReadError::Missing)
        ));
        assert!(matches!(
            repo.read("out/repo/broken/a.md"),
            Err(ReadError::BrokenLink)
        ));
    }
}
