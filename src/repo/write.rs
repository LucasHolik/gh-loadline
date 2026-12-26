//! Creates, changes and renames files. Nothing else in Loadline writes to disk, except that
//! `hook.rs` can create the one file of the pre-commit hook in `.git`.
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
    /// The same, but it is as good if another run makes this very change at the same moment.
    /// Only for a command of which all runs at once do the same.
    Ensure {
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
    /// Whether another run may take it instead. See `Change::Ensure`.
    is_shared: bool,
    /// Those that the file had under another name. A new one gets the usual ones.
    permissions: Option<Permissions>,
}

/// What Loadline created on the way and nobody asked for, as full paths.
#[derive(Default)]
struct Made {
    /// Unfinished and temporary files, which must go whatever happens.
    files: Vec<PathBuf>,
    /// Folders that a file needs, which stay unless the change fails.
    folders: Vec<PathBuf>,
}

impl Repo {
    /// Makes all of these changes, in this order, or none of them. The error is one
    /// or more sentences that are safe to print, and says what state things are in.
    ///
    /// Changes by others at the same moment are noticed as far as the system allows,
    /// but there is no lock. What must happen only once should come first in the list, such
    /// as the creation of a file, because of two runs that do the same, only one can create
    /// it. The files that this `Repo` lists stay as they were.
    pub fn write(&self, changes: &[Change]) -> Result<(), String> {
        let steps = self.steps(changes)?;
        let mut made = Made::default();
        let mut taken = Vec::new();
        for (index, step) in steps.iter().enumerate() {
            let Err(error) = self.take_step(step, &mut made) else {
                taken.push(step);
                continue;
            };
            // Another run has made this change just now, and may rely on those before it, so
            // they must stay. If a file is still to be created, only one of the runs can go on.
            let mut rest = steps[index..].iter();
            if rest.all(|own| own.is_shared)
                && let Some(new) = step.after
                && self.holds(step.path.as_ref(), new).unwrap_or(false)
            {
                let _ = remove_files(&mut made.files);
                continue;
            }
            let kept = self.undo(&taken, made);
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

    /// Finds out whether `write` could make these changes, as far as that shows without
    /// trying. The error is the one that it would give.
    pub fn check_changes(&self, changes: &[Change]) -> Result<(), String> {
        self.steps(changes).map(drop)
    }

    /// What to do for these changes, once it is known that each step can be taken.
    fn steps<'a>(&self, changes: &[Change<'a>]) -> Result<Vec<Step<'a>>, String> {
        let mut steps = Vec::new();
        for change in changes {
            let permissions = match change {
                Change::Rename { from, .. } => permissions_of(&self.root.join(from)).ok(),
                _ => None,
            };
            let is_shared = matches!(change, Change::Ensure { .. });
            let mut add = |path, before, after| {
                steps.push(Step {
                    path,
                    before,
                    after,
                    is_shared,
                    permissions: permissions.clone(),
                });
            };
            match *change {
                Change::Create { path, new } => add(path, None, Some(new)),
                Change::Replace { path, old, new } | Change::Ensure { path, old, new } => {
                    add(path, Some(old), Some(new));
                }
                Change::Rename { from, to, old, new } => {
                    add(to, None, Some(new));
                    add(from, Some(old), None);
                }
            }
        }
        // Most failures are found here, before anything has changed.
        for step in &steps {
            self.check_step(step)
                .map_err(|reason| format!("{} {reason} Nothing was changed.", step.path))?;
        }
        Ok(steps)
    }

    /// Why no file can be created in the folder of this path, whatever its name, as far
    /// as this shows without trying. It continues a sentence that starts with the path,
    /// ends with what to do, and is safe to print.
    pub fn explain_folder(&self, path: &FilePath) -> Option<String> {
        self.check_folders(path.as_ref()).err()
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
                    "exists already, and Loadline never overwrites a file. Something else may \
                     have created it just now, so try again. If that does not help, move it away."
                        .to_owned(),
                ),
                None => Ok(()),
            };
        };
        let Some(metadata) = metadata else {
            return Err("is gone. Try again.".to_owned());
        };
        let is_replaced = |real: FilePath| real.as_ref() == path;
        if !metadata.is_symlink()
            && self.links.contains_key(path)
            && self.locate(path).is_ok_and(is_replaced)
        {
            return Err(format!(
                "is a file now, but Git still has it as a symlink. Run `git rm --cached` and then \
                 `git add` with {}, and try again.",
                step.path
            ));
        }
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
            if cfg!(windows) && is_special_on_windows(&part.as_os_str().to_string_lossy()) {
                return Err(format!(
                    "is in {shown}, but on Windows no folder can have a name with a colon, or one \
                     that ends in a dot or space. Set another in loadline.toml."
                ));
            }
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
                return Err(format!(
                    "needs a folder at {shown}, but that is a file. Move it, or set another \
                     folder in loadline.toml."
                ));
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
            self.check_real(&folder, &real)?;
        }
        Ok(())
    }

    /// Checks where a folder really is, given its path from the top and in full. The
    /// error is like that of `check_step`.
    fn check_real(&self, folder: &Path, real: &Path) -> Result<(), String> {
        let shown = FilePath::from_the_top(folder);
        let Ok(real) = real.strip_prefix(&self.root) else {
            return Err(format!("is in {shown}, which leads out of the repository."));
        };
        // Such as `GIT~1`, which is another name for it on Windows.
        if real.components().any(|part| is_git(&part)) {
            return Err(format!(
                "is in {shown}, which is a folder of Git's own. Set another in loadline.toml."
            ));
        }
        if differs_in_case(real, folder) {
            return Err(format!(
                "is in {shown}, but the name of that folder is {} on disk. Write it with the \
                 same upper and lower case letters.",
                FilePath::from_the_top(real)
            ));
        }
        Ok(())
    }

    /// Takes one step. If it fails, `made` has everything that it leaves behind.
    fn take_step(&self, step: &Step, made: &mut Made) -> io::Result<()> {
        let path = self.root.join(step.path);
        match (step.before, step.after) {
            (None, Some(new)) => {
                self.create_folders(step.path.as_ref(), &mut made.folders)?;
                create(&path, new, step.permissions.as_ref(), &mut made.files)
            }
            (Some(old), Some(new)) => {
                let permissions = permissions_of(&path)?;
                let temporary = create_next_to(&path, new, &permissions, &mut made.files)?;
                made.files.push(temporary.clone());
                self.check_unchanged(step.path.as_ref(), old)?;
                fs::rename(&temporary, &path)?;
                made.files.pop();
                Ok(())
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

    /// Undoes steps that were taken, the last one first, and removes what was made on
    /// the way. Returns what is left, safe to print.
    fn undo(&self, steps: &[&Step], mut made: Made) -> Vec<String> {
        // This comes first, because the disk may be full.
        let _ = remove_files(&mut made.files);
        let mut left = Vec::new();
        for step in steps.iter().rev() {
            let back = Step {
                path: step.path,
                before: step.after,
                after: step.before,
                is_shared: false,
                permissions: step.permissions.clone(),
            };
            if let Err(error) = self.take_step(&back, &mut made) {
                let what = match (step.before, step.after) {
                    (None, _) => "was created",
                    (_, None) => "was removed",
                    _ => "was changed",
                };
                let error = printable(&error.to_string());
                left.push(format!("{} {what} ({error})", step.path));
            }
        }
        let mut stays = remove_files(&mut made.files);
        for folder in made.folders.into_iter().rev() {
            match fs::remove_dir(&folder) {
                // Somebody else has used it, or what is in it is named already.
                Err(error) if error.kind() == io::ErrorKind::DirectoryNotEmpty => {}
                Err(error) if !is_absent(&error) => stays.push((folder, error)),
                _ => {}
            }
        }
        left.extend(stays.into_iter().map(|(path, error)| {
            let path = FilePath::from_the_top(path.strip_prefix(&self.root).unwrap_or(&path));
            let error = printable(&error.to_string());
            format!("{path} was left behind ({error})")
        }));
        left
    }
}

/// Whether a part of a path is the folder that belongs to Git.
fn is_git(part: &Component) -> bool {
    part.as_os_str().eq_ignore_ascii_case(".git")
}

/// Whether Windows takes the name of a folder for another one, as `docs.` for `docs`,
/// or for a part of a file, as `docs:x`.
fn is_special_on_windows(name: &str) -> bool {
    name.contains(':') || name.ends_with(['.', ' '])
}

/// Such as "cannot be looked at: permission denied."
fn cannot(error: &io::Error) -> String {
    format!(
        "cannot be looked at: {}. Check its permissions and those of its folder.",
        printable(&error.to_string())
    )
}

/// Removes these files as far as it can, and returns those that stay, with why.
fn remove_files(files: &mut Vec<PathBuf>) -> Vec<(PathBuf, io::Error)> {
    let mut stay = Vec::new();
    files.retain(|file| match fs::remove_file(file) {
        Err(error) if !is_absent(&error) => {
            stay.push((file.clone(), error));
            true
        }
        _ => false,
    });
    stay
}

/// What a file that takes the place of this one is to allow: who may read, write or
/// run it, and nothing beyond that, such as running it as its owner.
fn permissions_of(path: &Path) -> io::Result<Permissions> {
    let permissions = path.symlink_metadata()?.permissions();
    #[cfg(unix)]
    let permissions = {
        use std::os::unix::fs::PermissionsExt;
        Permissions::from_mode(permissions.mode() & 0o777)
    };
    Ok(permissions)
}

/// Creates a file that must not exist, and closes it once it is filled. If that fails half
/// way, `unfinished` has its path.
fn create(
    path: &Path,
    contents: &[u8],
    permissions: Option<&Permissions>,
    unfinished: &mut Vec<PathBuf>,
) -> io::Result<()> {
    let mut options = OpenOptions::new();
    // This never follows a symlink, not even one that leads nowhere.
    options.write(true).create_new(true);
    // Nobody else may open it before it has its own permissions.
    #[cfg(unix)]
    if permissions.is_some() {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(path)?;
    unfinished.push(path.to_owned());
    fill(file, contents, permissions)?;
    unfinished.pop();
    Ok(())
}

/// Writes a file. One that has the permissions of another takes its place, so it must be
/// safely on disk before the other goes, or a crash could lose both. What is in a new file
/// is still where it came from, and waiting for the disk each time could take minutes for
/// thousands of files, above all on macOS.
fn fill(mut file: File, contents: &[u8], permissions: Option<&Permissions>) -> io::Result<()> {
    let Some(permissions) = permissions else {
        return file.write_all(contents);
    };
    file.set_permissions(permissions.clone())?;
    file.write_all(contents)?;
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
fn create_next_to(
    path: &Path,
    contents: &[u8],
    permissions: &Permissions,
    unfinished: &mut Vec<PathBuf>,
) -> io::Result<PathBuf> {
    for number in 1..=MOST_NAMES {
        let name = format!(".loadline-{}-{number}.tmp", process::id());
        let temporary = path.with_file_name(name);
        match create(&temporary, contents, Some(permissions), unfinished) {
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

    /// Not every command gives its files a name that somebody can choose.
    #[test]
    fn what_to_do_about_a_file_that_is_in_the_way_is_true_for_every_command() {
        let (_folder, repo) = sandbox();
        let a = path("docs/a.md");
        let changes = [Change::Create {
            path: &a,
            new: b"new",
        }];
        let error = repo.write(&changes).unwrap_err();
        assert!(error.contains("try again"), "{error}");
        assert!(!error.contains("title"), "{error}");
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

    /// B-007. The first change stands in for that of another run at the same moment, which
    /// the checks before cannot see coming either.
    #[test]
    fn a_change_that_another_run_has_made_is_no_failure() {
        let (_folder, repo) = sandbox();
        let (a, b) = (path("docs/a.md"), path("docs/b.md"));
        let (old, new) = (&b"old"[..], &b"new"[..]);
        let ensure = |new| Change::Ensure { path: &a, old, new };
        let replace = || Change::Replace { path: &a, old, new };
        let create = || Change::Create { path: &b, new };
        let before = state(&repo);
        for changes in [
            [ensure(new), ensure(new), ensure(b"other")],
            [ensure(new), ensure(new), create()],
            // Another run may have created a file with the same ID, and then this one must go.
            [replace(), create(), replace()],
        ] {
            let error = repo.write(&changes).unwrap_err();
            // This would say so if it had tried to undo the second one too.
            assert!(error.contains("Nothing was changed."), "{error}");
            assert_eq!(state(&repo), before);
        }
        // Another run may rely on what this one has created.
        repo.write(&[create(), ensure(new), ensure(new)]).unwrap();
        assert_eq!(state(&repo).len(), before.len() + 1);
        let a = fs::read_to_string(repo.root.join("docs/a.md")).unwrap();
        assert_eq!(a, "new");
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
            is_shared: false,
            permissions: None,
        };
        // Somebody has changed the one, and removed the other.
        assert_eq!(
            repo.undo(&[&created(&a), &created(&b)], Made::default()),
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

    /// Neither may what was made on the way. A folder stands in for a file that cannot
    /// be removed.
    #[test]
    fn what_cannot_be_removed_is_said() {
        let (_folder, repo) = sandbox();
        let full = |path: &str| repo.root.join(path);
        fs::create_dir(full("docs/empty")).unwrap();
        fs::write(full("docs/half.tmp"), "").unwrap();
        let made = Made {
            files: vec![full("docs/half.tmp"), full("docs"), full("docs/gone")],
            folders: vec![full("docs"), full("docs/empty")],
        };
        let left = repo.undo(&[], made);
        assert_eq!(left.len(), 1, "{left:?}");
        assert!(left[0].starts_with("docs was left behind ("), "{left:?}");
        assert!(!full("docs/half.tmp").exists() && !full("docs/empty").exists());
    }

    /// The same for a folder. A name that no system can have stands in for one that
    /// cannot be removed.
    #[test]
    fn a_folder_that_cannot_be_removed_is_said() {
        let (_folder, repo) = sandbox();
        let full = |path: &str| repo.root.join(path);
        fs::create_dir(full("docs/empty")).unwrap();
        let made = Made {
            files: Vec::new(),
            folders: vec![full("docs/new\0"), full("docs/empty"), full("docs/gone")],
        };
        let left = repo.undo(&[], made);
        assert_eq!(left.len(), 1, "{left:?}");
        let start = r"docs/new\u{0} was left behind (";
        assert!(left[0].starts_with(start), "{left:?}");
        assert!(!full("docs/empty").exists());
    }

    #[test]
    fn a_temporary_file_is_known_until_it_has_its_name() {
        let (_folder, repo) = sandbox();
        let a = path("docs/a.md");
        let step = |before| Step {
            path: &a,
            before: Some(before),
            after: Some(b"new"),
            is_shared: false,
            permissions: None,
        };
        let mut made = Made::default();
        assert!(repo.take_step(&step(b"other"), &mut made).is_err());
        assert_eq!(made.files.len(), 1);
        assert!(made.files[0].is_file());
        assert_eq!(repo.undo(&[], made), [""; 0]);
        assert_eq!(state(&repo).len(), 2);
        let mut made = Made::default();
        repo.take_step(&step(b"old"), &mut made).unwrap();
        assert_eq!(made.files, [""; 0].map(PathBuf::from));
    }

    /// Names on disk can differ from those in a path, and only some systems allow it.
    #[test]
    fn a_folder_is_judged_by_where_it_really_is() {
        let (folder, repo) = sandbox();
        for (own, real, expected) in [
            ("GIT~1/x", ".git/x", Some("which is a folder of Git's own")),
            ("a/x", "sub/.Git", Some("which is a folder of Git's own")),
            (
                "docs",
                "Docs",
                Some("the name of that folder is Docs on disk"),
            ),
            ("DOCUME~1", "documents", None),
            ("docs", "docs", None),
        ] {
            let result = repo.check_real(Path::new(own), &repo.root.join(real));
            match (result, expected) {
                (Err(error), Some(expected)) => assert!(error.contains(expected), "{error}"),
                (result, expected) => assert_eq!(result.err().as_deref(), expected, "{own}"),
            }
        }
        let outside = folder.path().canonicalize().unwrap();
        let error = repo.check_real(Path::new("docs"), &outside).unwrap_err();
        assert!(
            error.contains("which leads out of the repository"),
            "{error}"
        );
    }

    #[test]
    fn names_that_windows_changes_are_known() {
        for name in ["docs.", "docs ", "...", "docs:x", "C:"] {
            assert!(is_special_on_windows(name), "{name:?}");
        }
        for name in ["docs", ".docs", "do cs", "a.b", "日本"] {
            assert!(!is_special_on_windows(name), "{name:?}");
        }
        if cfg!(windows) {
            let (_folder, repo) = sandbox();
            let own = path("docs./b.md");
            let create = Change::Create {
                path: &own,
                new: b"new",
            };
            assert_refused(&repo, &[create], "on Windows no folder can have a name");
        }
    }

    #[cfg(unix)]
    mod permissions {
        use std::os::unix::fs::PermissionsExt;

        use super::*;

        fn mode(repo: &Repo, path: &str) -> u32 {
            let metadata = repo.root.join(path).metadata().unwrap();
            metadata.permissions().mode() & 0o7777
        }

        fn set_mode(repo: &Repo, path: &str, mode: u32) {
            fs::set_permissions(repo.root.join(path), Permissions::from_mode(mode)).unwrap();
        }

        /// Somebody who opens it too early could read all that comes later.
        #[test]
        fn a_private_file_is_private_from_the_start() {
            let (_folder, repo) = sandbox();
            set_mode(&repo, "docs/a.md", 0o600);
            let folder = repo.root.join("docs");
            let new = vec![b'x'; 16 << 20];
            let a = path("docs/a.md");
            let change = Change::Replace {
                path: &a,
                old: b"old",
                new: &new,
            };
            let is_done = std::sync::atomic::AtomicBool::new(false);
            let order = std::sync::atomic::Ordering::SeqCst;
            let seen = std::thread::scope(|scope| {
                let watcher = scope.spawn(|| {
                    let mut seen = std::collections::HashSet::new();
                    while !is_done.load(order) {
                        for entry in fs::read_dir(&folder).unwrap().flatten() {
                            if let Ok(metadata) = entry.path().symlink_metadata() {
                                seen.insert(metadata.permissions().mode() & 0o777);
                            }
                        }
                    }
                    seen
                });
                let written = repo.write(&[change]);
                is_done.store(true, order);
                written.unwrap();
                watcher.join().unwrap()
            });
            assert_eq!(seen, [0o600].into());
        }

        /// The new contents are not what somebody trusted to run as its owner.
        #[test]
        fn only_reading_writing_and_running_are_kept() {
            let (_folder, repo) = sandbox();
            set_mode(&repo, "docs/a.md", 0o4751);
            let (a, b) = (path("docs/a.md"), path("docs/b.md"));
            let replace = Change::Replace {
                path: &a,
                old: b"old",
                new: b"new",
            };
            repo.write(&[replace]).unwrap();
            assert_eq!(mode(&repo, "docs/a.md"), 0o751);
            let rename = || Change::Rename {
                from: &a,
                to: &b,
                old: b"new",
                new: b"newer",
            };
            // Undoing it gives them back.
            let create = Change::Create { path: &b, new: b"" };
            let error = repo.write(&[rename(), create]).unwrap_err();
            assert!(error.contains("Nothing was changed."), "{error}");
            assert_eq!(mode(&repo, "docs/a.md"), 0o751);
            repo.write(&[rename()]).unwrap();
            assert_eq!(mode(&repo, "docs/b.md"), 0o751);
        }
    }
}
