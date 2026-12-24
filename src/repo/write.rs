//! Creates, changes and renames files. Nothing else in Loadline writes to disk.
//!
//! It holds these promises. Nothing is written out of the repository, through a
//! symlink, into `.git`, or into a submodule or another repository. No file is
//! overwritten that is new or has changed since it was read. And either every
//! change is made, or none, or the error says exactly what is left.

use std::fs::{self, File, OpenOptions, Permissions};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::process;

use super::asked::differs_in_case;
use super::{FilePath, ReadError, Repo, is_absent};
use crate::text::printable;

/// How many names to try for a temporary file, in case some were left behind.
const MOST_NAMES: usize = 100;

/// One change to make. Contents are what a file has now, as they were read, or is
/// to have.
pub enum Change<'a> {
    /// Creates a file that must not exist, and the folders that it needs.
    Create { path: &'a FilePath, new: &'a [u8] },
    /// Replaces the contents of a file, and keeps its permissions.
    Replace {
        path: &'a FilePath,
        old: &'a [u8],
        new: &'a [u8],
    },
    /// Gives a file another name, which must not exist, and new contents. The file
    /// is there under one of its names, or both, at every moment.
    Rename {
        from: &'a FilePath,
        to: &'a FilePath,
        old: &'a [u8],
        new: &'a [u8],
    },
}

/// What happens to one path: it has these contents before and after, or nothing
/// where there is no file. Swapping the two undoes it.
struct Step<'a> {
    path: &'a FilePath,
    before: Option<&'a [u8]>,
    after: Option<&'a [u8]>,
    /// Those of a new file, unless they are the usual ones.
    permissions: Option<Permissions>,
}

impl Repo {
    /// Makes all of these changes, in this order, or none of them. The error is one
    /// or more sentences that are safe to print, and says what state things are in.
    ///
    /// Changes by others at the same moment are noticed as far as the system allows,
    /// but there is no lock. The files that this `Repo` lists stay as they were.
    pub fn write(&self, changes: &[Change]) -> Result<(), String> {
        let mut steps = Vec::new();
        for change in changes {
            let step = |path, before, after| Step {
                path,
                before,
                after,
                permissions: None,
            };
            match *change {
                Change::Create { path, new } => steps.push(step(path, None, Some(new))),
                Change::Replace { path, old, new } => {
                    steps.push(step(path, Some(old), Some(new)));
                }
                Change::Rename { from, to, old, new } => {
                    let known = self.root.join(from).symlink_metadata();
                    steps.push(Step {
                        permissions: known.ok().map(|known| known.permissions()),
                        ..step(to, None, Some(new))
                    });
                    steps.push(step(from, Some(old), None));
                }
            }
        }
        // Most failures are found here, before anything has changed.
        for step in &steps {
            self.check_step(step)
                .map_err(|reason| format!("{} {reason} Nothing was changed.", step.path))?;
        }

        let mut folders = Vec::new();
        for (index, step) in steps.iter().enumerate() {
            let Err(error) = self.take_step(step, &mut folders) else {
                continue;
            };
            let kept = self.undo(&steps[..index], &folders);
            let mut message = format!(
                "{} could not be {}: {}.",
                step.path,
                match (step.before, step.after) {
                    (None, _) => "created",
                    (_, None) => "removed",
                    _ => "changed",
                },
                printable(&error.to_string())
            );
            if kept.is_empty() {
                message.push_str(
                    " Nothing was changed. Check that the disk has room and that you may write \
                     there, then try again.",
                );
            } else {
                message.push_str(&format!(
                    " Loadline also failed to undo what it had done, so look at this by hand: {}.",
                    kept.join(", and ")
                ));
            }
            return Err(message);
        }
        Ok(())
    }

    /// Finds out whether a step can be taken, without changing anything. The error
    /// continues a sentence that starts with the path, and ends with what to do.
    fn check_step(&self, step: &Step) -> Result<(), String> {
        let path = step.path.as_ref();
        self.check_folders(path)?;
        let full = self.root.join(path);
        let metadata = match full.symlink_metadata() {
            Ok(metadata) => Some(metadata),
            Err(error) if is_absent(&error) => None,
            Err(error) => return Err(cannot(&error)),
        };
        let Some(before) = step.before else {
            // One that leads nowhere is still in the way.
            return match metadata {
                Some(_) => Err(
                    "exists already, and Loadline never overwrites a file. Try again, \
                                or use another title or name."
                        .to_owned(),
                ),
                None => Ok(()),
            };
        };
        let Some(metadata) = metadata else {
            return Err("is gone. Try again.".to_owned());
        };
        if metadata.is_symlink() || self.links.contains_key(path) {
            return Err(
                "is a symlink, and Loadline never writes through one. Use the file that it leads \
                 to."
                .to_owned(),
            );
        }
        if !metadata.is_file() {
            return Err("is not a regular file.".to_owned());
        }
        // Where only the folder decides, a read-only file could be replaced.
        let is_writable = !metadata.permissions().readonly();
        if !is_writable || OpenOptions::new().write(true).open(&full).is_err() {
            return Err("is read-only. Allow writing to it, then try again.".to_owned());
        }
        if !self.holds(path, before).map_err(|error| cannot(&error))? {
            return Err("changed after Loadline read it. Try again.".to_owned());
        }
        Ok(())
    }

    /// Whether a file has exactly these contents.
    fn holds(&self, path: &Path, contents: &[u8]) -> io::Result<bool> {
        match self.read(path) {
            Ok(found) => Ok(found == contents),
            Err(ReadError::Io(error)) => Err(error),
            Err(_) => Ok(false),
        }
    }

    /// Checks every folder on the way to a path, as far as they exist. The error is
    /// like that of `check_step`.
    fn check_folders(&self, path: &Path) -> Result<(), String> {
        let is_git = |part: &Component| {
            let name = part.as_os_str();
            name.eq_ignore_ascii_case(".git")
        };
        let mut parts = path.components().peekable();
        let is_plain = |part: Component| matches!(part, Component::Normal(_)) && !is_git(&part);
        if parts.peek().is_none() || !path.components().all(is_plain) {
            return Err("is not a path that Loadline may write to.".to_owned());
        }
        let mut folder = PathBuf::new();
        while let Some(part) = parts.next() {
            if parts.peek().is_none() {
                break;
            }
            folder.push(part);
            let full = self.root.join(&folder);
            let shown = FilePath::from_the_top(&folder);
            let kind = match full.symlink_metadata() {
                Ok(metadata) => metadata.file_type(),
                Err(error) if is_absent(&error) => break,
                Err(error) => return Err(cannot(&error)),
            };
            // Git may have checked a symlink out as a text file (E-008).
            if kind.is_symlink() || !kind.is_dir() && self.links.contains_key(&folder) {
                return Err(format!(
                    "is in {shown}, which is a symlink, and Loadline never writes through one. \
                     Use the folder that it leads to, or set another in loadline.toml."
                ));
            }
            if !kind.is_dir() {
                return Err(format!("needs a folder at {shown}, but that is a file."));
            }
            let is_there = |name: &str| full.join(name).symlink_metadata().is_ok();
            // A submodule that is not checked out is an empty folder. A repository
            // may have its Git folder under any name, and so may a bare one.
            if self.nested.contains(&folder)
                || is_there(".git")
                || ["HEAD", "objects", "refs"].into_iter().all(is_there)
            {
                return Err(format!(
                    "is in {shown}, which is a submodule, another repository or a folder of Git's \
                     own, where Loadline never writes. Run Loadline inside it, or set another \
                     folder in loadline.toml."
                ));
            }
            // Whatever the names say, this is where it would be written.
            let real = full.canonicalize().map_err(|error| cannot(&error))?;
            let Ok(real) = real.strip_prefix(&self.root) else {
                return Err(format!("is in {shown}, which leads out of the repository."));
            };
            if differs_in_case(real, &folder) {
                return Err(format!(
                    "is in {shown}, but the name of that folder is {} on disk. Write it with the \
                     same upper and lower case letters.",
                    FilePath::from_the_top(real)
                ));
            }
        }
        Ok(())
    }

    /// Takes one step. If it fails, it leaves no file behind, but `folders` has those
    /// that it created.
    fn take_step(&self, step: &Step, folders: &mut Vec<PathBuf>) -> io::Result<()> {
        let path = self.root.join(step.path);
        match (step.before, step.after) {
            (None, Some(new)) => {
                self.create_folders(step.path.as_ref(), folders)?;
                create(&path, new, step.permissions.as_ref())
            }
            (Some(old), Some(new)) => {
                let permissions = path.symlink_metadata()?.permissions();
                let temporary = create_next_to(&path, new, &permissions)?;
                let replaced = self
                    .check_unchanged(step.path.as_ref(), old)
                    .and_then(|()| fs::rename(&temporary, &path));
                if replaced.is_err() {
                    let _ = fs::remove_file(&temporary);
                }
                replaced
            }
            (Some(old), None) => {
                self.check_unchanged(step.path.as_ref(), old)?;
                fs::remove_file(&path)
            }
            (None, None) => Ok(()),
        }
    }

    fn check_unchanged(&self, path: &Path, contents: &[u8]) -> io::Result<()> {
        if self.holds(path, contents)? {
            Ok(())
        } else {
            Err(io::Error::other("something else changed it just now"))
        }
    }

    /// Creates the folders that a file needs, and adds those that were not there.
    fn create_folders(&self, path: &Path, folders: &mut Vec<PathBuf>) -> io::Result<()> {
        let mut missing: Vec<_> = path.ancestors().skip(1).collect();
        missing.reverse();
        for folder in missing {
            let folder = self.root.join(folder);
            match fs::create_dir(&folder) {
                Ok(()) => folders.push(folder),
                Err(_) if folder.is_dir() => {}
                Err(error) => return Err(error),
            }
        }
        // Something may have put a symlink there since it was checked.
        self.check_folders(path).map_err(io::Error::other)
    }

    /// Undoes steps that were taken, the last one first. Returns what is left of
    /// them, safe to print.
    fn undo(&self, steps: &[Step], folders: &[PathBuf]) -> Vec<String> {
        let mut left = Vec::new();
        for step in steps.iter().rev() {
            let back = Step {
                path: step.path,
                before: step.after,
                after: step.before,
                permissions: None,
            };
            if let Err(error) = self.take_step(&back, &mut Vec::new()) {
                let what = match (step.before, step.after) {
                    (None, _) => "was created",
                    (_, None) => "was removed",
                    _ => "was changed",
                };
                let error = printable(&error.to_string());
                left.push(format!("{} {what} ({error})", step.path));
            }
        }
        for folder in folders.iter().rev() {
            // It is only empty if nobody else has used it.
            let _ = fs::remove_dir(folder);
        }
        left
    }
}

/// Such as "cannot be looked at: permission denied."
fn cannot(error: &io::Error) -> String {
    format!(
        "cannot be looked at: {}. Check its permissions and those of its folder.",
        printable(&error.to_string())
    )
}

/// Creates a file that must not exist, or leaves nothing.
fn create(path: &Path, contents: &[u8], permissions: Option<&Permissions>) -> io::Result<()> {
    // This never follows a symlink, not even one that leads nowhere.
    let file = OpenOptions::new().write(true).create_new(true).open(path)?;
    let written = fill(file, contents, permissions);
    if written.is_err() {
        let _ = fs::remove_file(path);
    }
    written
}

/// Writes a file, and closes it once it is safely on disk.
fn fill(mut file: File, contents: &[u8], permissions: Option<&Permissions>) -> io::Result<()> {
    file.write_all(contents)?;
    if let Some(permissions) = permissions {
        file.set_permissions(permissions.clone())?;
    }
    match file.sync_all() {
        // Some file systems cannot do this.
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::Unsupported | io::ErrorKind::InvalidInput
            ) =>
        {
            Ok(())
        }
        result => result,
    }
}

/// Creates a temporary file in the folder of another one, and returns its path.
fn create_next_to(path: &Path, contents: &[u8], permissions: &Permissions) -> io::Result<PathBuf> {
    for number in 1..=MOST_NAMES {
        let name = format!(".loadline-{}-{number}.tmp", process::id());
        let temporary = path.with_file_name(name);
        match create(&temporary, contents, Some(permissions)) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            result => return result.map(|()| temporary),
        }
    }
    Err(io::Error::other(
        "too many temporary files of Loadline are in its folder",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A repository with one file, which may say anything about itself.
    fn sandbox() -> (tempfile::TempDir, Repo) {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("repo");
        fs::create_dir_all(root.join("docs")).unwrap();
        fs::write(root.join("docs/a.md"), "old").unwrap();
        let repo = Repo::with_files(&root, &["docs/a.md"]);
        (folder, repo)
    }

    fn path(path: &str) -> FilePath {
        FilePath::from_the_top(Path::new(path))
    }

    /// Every name in the repository, with the contents of files.
    fn state(repo: &Repo) -> Vec<(PathBuf, String)> {
        let mut found = Vec::new();
        let mut folders = vec![repo.root.clone()];
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                let contents = fs::read_to_string(&path).unwrap_or_default();
                if path.symlink_metadata().unwrap().is_dir() {
                    folders.push(path.clone());
                }
                found.push((path, contents));
            }
        }
        found.sort();
        found
    }

    #[track_caller]
    fn assert_refused(repo: &Repo, changes: &[Change], expected: &str) {
        let before = state(repo);
        let error = repo.write(changes).unwrap_err();
        assert!(error.contains(expected), "{error}");
        assert!(error.contains("Nothing was changed."), "{error}");
        assert_eq!(state(repo), before);
    }

    #[test]
    fn no_file_is_overwritten() {
        let (_folder, repo) = sandbox();
        let (a, b, docs) = (path("docs/a.md"), path("docs/b.md"), path("docs"));
        let create = |path| Change::Create { path, new: b"new" };
        assert_refused(&repo, &[create(&a)], "docs/a.md exists already");
        assert_refused(&repo, &[create(&docs)], "docs exists already");
        fs::write(repo.root.join("docs/b.md"), "other").unwrap();
        let rename = Change::Rename {
            from: &a,
            to: &b,
            old: b"old",
            new: b"new",
        };
        assert_refused(&repo, &[rename], "docs/b.md exists already");
        // Two changes that are fine alone.
        let c = path("docs/c/c.md");
        assert_refused(
            &repo,
            &[create(&c), create(&c)],
            "docs/c/c.md could not be created",
        );
    }

    /// A symlink that leads nowhere is not a free name.
    #[cfg(unix)]
    #[test]
    fn a_symlink_at_the_path_itself_is_not_followed() {
        use std::os::unix::fs::symlink;

        let (folder, repo) = sandbox();
        let outside = folder.path().join("outside.md");
        let link = path("docs/link.md");
        symlink(&outside, repo.root.join("docs/link.md")).unwrap();
        let create = Change::Create {
            path: &link,
            new: b"new",
        };
        assert_refused(&repo, &[create], "docs/link.md exists already");
        fs::write(&outside, "old").unwrap();
        let replace = Change::Replace {
            path: &link,
            old: b"old",
            new: b"new",
        };
        assert_refused(&repo, &[replace], "docs/link.md is a symlink");
        assert_eq!(fs::read_to_string(&outside).unwrap(), "old");
    }

    #[test]
    fn a_file_that_has_changed_is_left_alone() {
        let (_folder, repo) = sandbox();
        let (a, b, gone) = (path("docs/a.md"), path("docs/b.md"), path("docs/gone.md"));
        let replace = |path| Change::Replace {
            path,
            old: b"older",
            new: b"new",
        };
        assert_refused(
            &repo,
            &[replace(&a)],
            "docs/a.md changed after Loadline read it",
        );
        assert_refused(&repo, &[replace(&gone)], "docs/gone.md is gone");
        let rename = Change::Rename {
            from: &a,
            to: &b,
            old: b"older",
            new: b"new",
        };
        assert_refused(&repo, &[rename], "docs/a.md changed after Loadline read it");
    }

    #[test]
    fn a_path_out_of_the_files_of_a_repository_is_refused() {
        let (_folder, repo) = sandbox();
        for own in [
            "../a.md",
            "docs/../../a.md",
            "/a.md",
            "",
            ".git/a",
            "docs/.GIT/a",
        ] {
            let own = path(own);
            let create = Change::Create {
                path: &own,
                new: b"new",
            };
            assert_refused(&repo, &[create], "is not a path that Loadline may write to");
        }
    }

    /// The checks before cannot see this coming, as when a disk is full.
    #[test]
    fn earlier_changes_are_undone_if_a_later_one_fails() {
        let (_folder, repo) = sandbox();
        let (a, b) = (path("docs/a.md"), path("docs/new/deep/b.md"));
        let changes = [
            Change::Create {
                path: &b,
                new: b"new",
            },
            Change::Replace {
                path: &a,
                old: b"old",
                new: b"new",
            },
            Change::Create {
                path: &b,
                new: b"new",
            },
        ];
        let before = state(&repo);
        // The first has taken the name of the last.
        assert!(
            repo.write(&changes)
                .unwrap_err()
                .contains("Nothing was changed.")
        );
        assert_eq!(state(&repo), before);
        // Both of the others work, and leave nothing else.
        repo.write(&changes[..2]).unwrap();
        let after = state(&repo);
        assert_eq!(after.len(), before.len() + 3, "{after:?}");
        assert_eq!(
            fs::read_to_string(repo.root.join("docs/a.md")).unwrap(),
            "new"
        );
    }

    /// If it cannot undo something, it must not claim that nothing was changed.
    #[test]
    fn what_cannot_be_undone_is_said() {
        let (_folder, repo) = sandbox();
        let (a, b) = (path("docs/a.md"), path("docs/b.md"));
        let created = |path| Step {
            path,
            before: None,
            after: Some(b"new"),
            permissions: None,
        };
        // Somebody has changed the one, and removed the other.
        assert_eq!(
            repo.undo(&[created(&a), created(&b)], &[]),
            [
                "docs/b.md was created (something else changed it just now)",
                "docs/a.md was created (something else changed it just now)",
            ]
        );
        assert_eq!(
            fs::read_to_string(repo.root.join("docs/a.md")).unwrap(),
            "old"
        );
    }
}
