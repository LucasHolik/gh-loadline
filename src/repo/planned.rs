//! A repository as it would be if some files had other contents, so that a command can
//! find out what a change does before it makes it.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use super::{FilePath, MAX_LINKS, Repo, path_from_bytes};

/// What files are to have, by their real paths from the top.
#[derive(Clone, Default)]
pub(super) struct Planned(HashMap<PathBuf, Vec<u8>>);

impl Planned {
    pub(super) fn get(&self, real: impl AsRef<Path>) -> Option<&[u8]> {
        self.0.get(real.as_ref()).map(Vec::as_slice)
    }
}

impl Repo {
    /// The same repository, but with these contents in these files, which exist only in
    /// memory. Everything that reads files sees them, and nothing on disk changes.
    ///
    /// Each path is what `locate` gives, or that of a new file in a folder that exists.
    /// They all count as files that Git lists, even if it ignores them.
    pub fn with<'c>(&self, files: impl IntoIterator<Item = (&'c FilePath, &'c [u8])>) -> Self {
        let mut repo = self.clone();
        for (path, contents) in files {
            repo.planned
                .0
                .insert(path.as_ref().to_owned(), contents.to_owned());
            repo.deleted.remove(path.as_ref());
            if let Err(place) = repo.files.binary_search(path) {
                repo.files.insert(place, path.clone());
            }
        }
        repo
    }

    /// The planned file that a path leads to, if nothing is there on disk. The path may be
    /// a symlink that led nowhere until now.
    pub(super) fn find_planned(&self, path: &Path) -> Option<PathBuf> {
        if self.planned.0.is_empty() {
            return None;
        }
        let mut path = self.root.join(path);
        let mut followed = HashSet::new();
        while followed.len() <= MAX_LINKS && followed.insert(path.clone()) {
            let folder = path.parent()?.canonicalize().ok()?;
            let real = folder.join(path.file_name()?);
            let from_the_top = real.strip_prefix(&self.root).ok()?;
            if self.planned.0.contains_key(from_the_top) {
                return Some(from_the_top.to_owned());
            }
            path = folder.join(fs::read_link(&real).ok()?);
        }
        None
    }

    /// The path that a file has on disk if that differs from this one, a name at the top,
    /// only in upper and lower case, whether or not this system sees a difference.
    pub fn in_other_case(&self, name: &str) -> Option<FilePath> {
        let own = path_from_bytes(name.as_bytes())?;
        let is_other = |path: &&FilePath| {
            let path = path.as_ref();
            path != own && path.as_os_str().eq_ignore_ascii_case(name)
        };
        let is_listed = |path: &FilePath| path.as_ref() == own;
        if self.files.iter().any(is_listed) {
            return None;
        }
        let on_disk = self.locate(name).ok();
        let on_disk = on_disk.as_ref().filter(is_other);
        on_disk.or(self.files.iter().find(is_other)).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::super::ReadError;
    use super::*;

    fn path(path: &str) -> FilePath {
        FilePath::from_the_top(Path::new(path))
    }

    #[test]
    fn a_plan_is_seen_and_changes_nothing() {
        let folder = tempfile::tempdir().unwrap();
        fs::write(folder.path().join("a.md"), "old").unwrap();
        let repo = Repo::with_files(folder.path(), &["a.md"]);
        let (a, b) = (path("a.md"), path("b.md"));
        let planned = repo.with([(&a, &b"new"[..]), (&b, b"created")]);
        assert_eq!(planned.read("./a.md").unwrap(), b"new");
        assert_eq!(planned.read("b.md").unwrap(), b"created");
        assert_eq!(planned.size("b.md").unwrap(), 7);
        // Through a folder that is not there, it is found where a real file is: on Windows.
        let on_disk = repo.locate("x/../a.md").is_ok();
        assert_eq!(planned.locate("x/../b.md").is_ok(), on_disk);
        assert_eq!(planned.files(), [a.clone(), b]);
        assert_eq!(repo.read("a.md").unwrap(), b"old");
        assert!(matches!(repo.read("b.md"), Err(ReadError::Missing)));
        assert_eq!(repo.files(), [a]);
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_plan_that_is_too_large_is_refused_like_a_file() {
        let folder = tempfile::tempdir().unwrap();
        let repo = Repo::with_files(folder.path(), &[]);
        let huge = vec![b'x'; super::super::MAX_SIZE as usize + 1];
        let planned = repo.with([(&path("a.md"), huge.as_slice())]);
        let read = planned.read("a.md");
        assert!(matches!(read, Err(ReadError::TooLarge { .. })));
    }

    #[cfg(unix)]
    #[test]
    fn a_link_that_led_nowhere_leads_to_a_new_file() {
        use std::os::unix::fs::symlink;

        let folder = tempfile::tempdir().unwrap();
        symlink("b.md", folder.path().join("a.md")).unwrap();
        symlink("loop.md", folder.path().join("loop.md")).unwrap();
        let repo = Repo::with_files(folder.path(), &["a.md", "loop.md"]);
        assert!(matches!(repo.read("a.md"), Err(ReadError::BrokenLink)));
        let planned = repo.with([(&path("b.md"), &b"new"[..])]);
        assert_eq!(planned.read("a.md").unwrap(), b"new");
        assert_eq!(planned.locate("a.md").unwrap(), path("b.md"));
        assert!(planned.read("loop.md").is_err());
    }
}
