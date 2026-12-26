//! The pre-commit hook of a repository: where Git looks for it, what is there, and
//! `create_pre_commit_hook`. That one function is the only exception to the rule that
//! Loadline writes nothing into `.git`, and creating this one file is all that it can do.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use super::{
    FilePath, Repo, failure, git_with_its_hooks, is_absent, is_on_network, path_from_git,
    read_bounded,
};
use crate::text::printable;

const NAME: &str = "pre-commit";
/// What Git for Windows runs if there is no file with the other name.
const PROGRAM: &str = "pre-commit.exe";

/// The place where Git looks for the pre-commit hook. Every path in it is one from the
/// top of the repository, or a whole one if it is not below that, and safe to print.
pub struct HookPlace {
    /// The hook that is there, or the one that could be.
    pub path: String,
    pub found: Hook,
    /// Set if the folder is not this repository's own, so that nothing is created in it.
    pub shared: Option<SharedFolder>,
}

/// What is at the path of a hook.
pub enum Hook {
    Missing,
    /// A file, or a link to one.
    File {
        /// Its text, if it has any and is not outside the repository through a link.
        text: Option<String>,
        /// Whether Git runs it. On Unix, it ignores one that is not executable.
        is_run: bool,
    },
    /// Something that Git cannot run, such as a folder or a link that leads nowhere.
    NotAFile,
}

/// A folder of hooks that somebody chose, which many repositories may use.
pub struct SharedFolder {
    /// How it was chosen, as the start of a sentence.
    pub reason: String,
    pub path: String,
    /// Whether it is a folder, or could become one.
    pub is_usable: bool,
    /// How to have Git look in the usual folder again, as an instruction.
    pub how_to_undo: &'static str,
}

impl Repo {
    /// Finds out where Git looks for the pre-commit hook, and what is there. The error is
    /// one or more sentences that are safe to print.
    pub fn pre_commit_hook(&self) -> Result<HookPlace, String> {
        self.look_at_hook().map(|(place, _)| place)
    }

    /// Creates the pre-commit hook with this text, which must not exist, and allows running
    /// it. The error is one or more sentences that are safe to print, and nothing is left
    /// behind.
    pub fn create_pre_commit_hook(&self, text: &str) -> Result<(), String> {
        let (place, folder) = self.look_at_hook()?;
        create_if_missing(&place, &folder, |file| {
            file.write_all(text.as_bytes())?;
            // Git ignores the file until this, so it never runs half of it.
            make_executable(file)
        })
    }

    /// Also gives the folder.
    fn look_at_hook(&self) -> Result<(HookPlace, PathBuf), String> {
        let chosen = chosen_folder()?;
        // Git finds no path for a setting that is empty.
        let folder = match &chosen {
            Some(chosen) if chosen.is_empty() => PathBuf::new(),
            _ => ask_for_folder(&["--git-path", "hooks"])?,
        };
        // Whatever Git says about its config, nothing is created anywhere else.
        if chosen.is_none() && !is_own(&folder, &ask_for_folder(&["--git-common-dir"])?) {
            return Err(format!(
                "Git looks for hooks in {}, which is not the usual folder of this repository, and \
                 names no setting that says so. Add a hook there by hand if you want one.",
                self.show(&folder)
            ));
        }
        let is_far = chosen.is_some() && is_on_network(&folder);
        let kind = match folder.symlink_metadata() {
            _ if is_far => None,
            Ok(kind) => Some(kind),
            Err(error) if is_absent(&error) => None,
            Err(error) => return Err(cannot_look(&self.show(&folder), &error)),
        };
        let is_link = kind.as_ref().is_some_and(|kind| kind.is_symlink());
        let is_folder = is_link && folder.is_dir() || kind.as_ref().is_some_and(|own| own.is_dir());
        let is_usable = is_folder || kind.is_none() && !folder.as_os_str().is_empty();
        let reason = match &chosen {
            Some(chosen) if chosen.is_empty() => {
                Some("core.hooksPath is set to an empty value in the config of Git".to_owned())
            }
            Some(chosen) => Some(format!(
                "core.hooksPath is set to `{}` in the config of Git",
                printable(chosen)
            )),
            None if is_link => Some(format!("{} is a symlink", self.show(&folder))),
            None => None,
        };
        if reason.is_none() && !is_usable {
            return Err(format!(
                "Git looks for hooks in {}, but that is not a folder. Move it away, then try again.",
                self.show(&folder)
            ));
        }
        let (name, found) = if is_folder {
            self.find_hook(&folder)?
        } else {
            (NAME, Hook::Missing)
        };
        let place = HookPlace {
            path: self.show(&folder.join(name)),
            found,
            shared: reason.map(|reason| SharedFolder {
                reason,
                path: self.show(&folder),
                is_usable,
                how_to_undo: if chosen.is_some() {
                    "remove that setting, which `git config --show-origin core.hooksPath` finds"
                } else {
                    "remove that link"
                },
            }),
        };
        Ok((place, folder))
    }

    /// Finds the hook in a folder, and the name that it has.
    fn find_hook(&self, folder: &Path) -> Result<(&'static str, Hook), String> {
        for name in [NAME, PROGRAM] {
            let path = folder.join(name);
            let link = match path.symlink_metadata() {
                Ok(kind) => kind.is_symlink(),
                Err(error) if is_absent(&error) => continue,
                Err(error) => return Err(cannot_look(&self.show(&path), &error)),
            };
            let Some(metadata) = fs::metadata(&path).ok().filter(|kind| kind.is_file()) else {
                return Ok((name, Hook::NotAFile));
            };
            // Loadline reads nothing out of the repository through a link.
            let is_ours = |path: &Path| {
                path.canonicalize()
                    .is_ok_and(|own| own.starts_with(&self.root))
            };
            let text = if link && !is_ours(&path) {
                None
            } else {
                let file = File::open(&path).ok();
                let read = file.and_then(|file| read_bounded(file, metadata.len()).ok());
                read.and_then(|contents| String::from_utf8(contents).ok())
            };
            let is_run = is_executable(&metadata);
            return Ok((name, Hook::File { text, is_run }));
        }
        Ok((NAME, Hook::Missing))
    }

    /// Such as `.git/hooks`, or the whole path of what is not below the top.
    fn show(&self, path: &Path) -> String {
        // Git gives whole paths in another form than the system, above all on Windows, so
        // the longest part that exists is compared in the form of the system.
        for part in path.ancestors() {
            let Ok(real) = part.canonicalize() else {
                continue;
            };
            // The name of a link says more than where it leads.
            let shown = match (part == path, part.parent(), part.file_name()) {
                (true, Some(parent), Some(name)) => {
                    parent.canonicalize().map_or(real, |own| own.join(name))
                }
                _ => real,
            };
            if let (Ok(own), Ok(rest)) = (shown.strip_prefix(&self.root), path.strip_prefix(part)) {
                return FilePath::from_the_top(&own.join(rest)).to_string();
            }
            break;
        }
        let path = path.to_string_lossy();
        if cfg!(windows) {
            printable(&path.replace('\\', "/"))
        } else {
            printable(&path)
        }
    }
}

/// The value of `core.hooksPath`, wherever it is set. It may be empty.
fn chosen_folder() -> Result<Option<String>, String> {
    let output = run(git_with_its_hooks().args(["config", "-z", "--get", "core.hooksPath"]))?;
    match output.status.code() {
        Some(0) => {
            let value = output.stdout.strip_suffix(b"\0").unwrap_or(&output.stdout);
            Ok(Some(String::from_utf8_lossy(value).into_owned()))
        }
        // It is not set.
        Some(1) => Ok(None),
        _ => Err(failure(&output).to_string()),
    }
}

/// Whether a folder of hooks is the usual one of the repository with this Git folder, or a
/// link in its place. It need not exist.
fn is_own(folder: &Path, git_folder: &Path) -> bool {
    let real = |path: &Path| path.canonicalize().ok();
    let parent = folder.parent().and_then(real);
    folder.file_name().is_some_and(|name| name == "hooks")
        && parent.is_some()
        && parent == real(git_folder)
}

/// A whole path that `git rev-parse` gives for this question. It need not exist.
fn ask_for_folder(question: &[&str]) -> Result<PathBuf, String> {
    // With `--path-format=absolute`, Git would follow symlinks, and nobody would know that
    // the folder is one.
    let output = run(git_with_its_hooks().arg("rev-parse").args(question))?;
    if !output.status.success() {
        return Err(failure(&output).to_string());
    }
    let path = path_from_git(&output.stdout).map_err(|error| error.to_string())?;
    if path.has_root() {
        return Ok(path);
    }
    // It is one from the current folder, whose own path has no symlinks, so that two dots
    // cancel the name before them.
    let mut folder = std::env::current_dir().map_err(|error| {
        let error = printable(&error.to_string());
        format!("The current folder cannot be looked at: {error}. Try again in another one.")
    })?;
    for part in path.components() {
        match part {
            Component::ParentDir => {
                folder.pop();
            }
            Component::Normal(name) => folder.push(name),
            _ => {}
        }
    }
    Ok(folder)
}

fn run(command: &mut Command) -> Result<std::process::Output, String> {
    command.output().map_err(|error| {
        let error = printable(&error.to_string());
        format!("Git could not be run: {error}. Try again.")
    })
}

fn cannot_look(path: &str, error: &io::Error) -> String {
    let error = printable(&error.to_string());
    format!(
        "{path}, where Git looks for hooks, cannot be looked at: {error}. Check the permissions, \
         then try again."
    )
}

fn cannot_create(path: &str, error: &io::Error) -> String {
    let error = printable(&error.to_string());
    format!(
        "{path} could not be created: {error}. Check that the disk has room and that you may \
         write there, then try again."
    )
}

/// Creates the hook, and its folder if need be, only where nothing was found and the folder
/// is this repository's own. If that or `fill` fails, nothing is left behind.
fn create_if_missing(
    place: &HookPlace,
    folder: &Path,
    fill: impl FnOnce(&mut File) -> io::Result<()>,
) -> Result<(), String> {
    if place.shared.is_some() || !matches!(place.found, Hook::Missing) {
        return Err(format!(
            "Something else has changed {} or its folder just now. Try again.",
            place.path
        ));
    }
    let is_new = match fs::create_dir(folder) {
        Ok(()) => true,
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => false,
        Err(error) => return Err(cannot_create(&place.path, &error)),
    };
    create(&folder.join(NAME), fill).map_err(|error| {
        if is_new {
            let _ = fs::remove_dir(folder);
        }
        cannot_create(&place.path, &error)
    })
}

/// Creates a file, which must not exist, or leaves nothing behind.
fn create(path: &Path, fill: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
    // This never follows a symlink, not even one that leads nowhere.
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    let filled = fill(&mut file);
    drop(file);
    filled.inspect_err(|_| {
        let _ = fs::remove_file(path);
    })
}

/// Lets everybody run the file who may read it, which the umask has decided.
#[cfg(unix)]
fn make_executable(file: &File) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut permissions = file.metadata()?.permissions();
    let mode = permissions.mode();
    permissions.set_mode(mode | (mode & 0o444) >> 2);
    file.set_permissions(permissions)
}

/// Git for Windows looks at the first line of a file, not at permissions.
#[cfg(not(unix))]
fn make_executable(_: &File) -> io::Result<()> {
    Ok(())
}

#[cfg(unix)]
fn is_executable(metadata: &fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    metadata.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn is_executable(_: &fs::Metadata) -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(found: Hook) -> HookPlace {
        HookPlace {
            path: ".git/hooks/pre-commit".to_owned(),
            found,
            shared: None,
        }
    }

    fn fill(file: &mut File) -> io::Result<()> {
        file.write_all(b"ours")
    }

    fn fail(file: &mut File) -> io::Result<()> {
        fill(file)?;
        Err(io::Error::other("the disk is full"))
    }

    /// What was found may be out of date, so the file counts too.
    #[test]
    fn a_file_that_exists_is_never_changed_or_removed() {
        let top = tempfile::tempdir().unwrap();
        let path = top.path().join(NAME);
        for old in ["theirs, which is longer", ""] {
            fs::write(&path, old).unwrap();
            for fill in [fill, fail] {
                let error = create(&path, fill).unwrap_err();
                assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
                let failed = create_if_missing(&place(Hook::Missing), top.path(), fill);
                assert!(failed.unwrap_err().contains("could not be created: "));
                assert_eq!(fs::read_to_string(&path).unwrap(), old);
            }
        }
    }

    // Creating symlinks on Windows needs a privilege that a user may not have.
    #[cfg(unix)]
    #[test]
    fn a_link_that_leads_nowhere_is_not_followed() {
        let top = tempfile::tempdir().unwrap();
        let path = top.path().join(NAME);
        std::os::unix::fs::symlink("gone", &path).unwrap();
        assert!(create(&path, fill).is_err());
        assert!(path.is_symlink() && !top.path().join("gone").exists());
    }

    #[test]
    fn nothing_is_created_where_something_was_found() {
        let top = tempfile::tempdir().unwrap();
        let folder = top.path().join("hooks");
        let is_there = Hook::File {
            text: None,
            is_run: true,
        };
        let shared = HookPlace {
            shared: Some(SharedFolder {
                reason: String::new(),
                path: String::new(),
                is_usable: true,
                how_to_undo: "",
            }),
            ..place(Hook::Missing)
        };
        for place in [place(is_there), place(Hook::NotAFile), shared] {
            let failed = create_if_missing(&place, &folder, fill);
            assert!(failed.unwrap_err().contains("Something else has changed"));
            assert!(!folder.exists());
        }
    }

    #[test]
    fn a_failure_leaves_nothing_behind() {
        let top = tempfile::tempdir().unwrap();
        let folder = top.path().join("hooks");
        let place = place(Hook::Missing);
        assert!(create_if_missing(&place, &folder, fail).is_err());
        assert!(!folder.exists());
        // Only what is new goes.
        fs::create_dir(&folder).unwrap();
        let failed = create_if_missing(&place, &folder, fail).unwrap_err();
        assert!(failed.contains("could not be created: the disk is full."));
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
        create_if_missing(&place, &folder, fill).unwrap();
        assert_eq!(fs::read(folder.join(NAME)).unwrap(), b"ours");
    }

    #[test]
    fn only_the_usual_folder_is_the_own_one() {
        let top = tempfile::tempdir().unwrap();
        let git = top.path().join("git");
        let other = top.path().join("other");
        fs::create_dir(&git).unwrap();
        fs::create_dir(&other).unwrap();
        assert!(is_own(&git.join("hooks"), &git));
        assert!(is_own(&git.join("hooks"), &other.join("../git")));
        assert!(!is_own(&other.join("hooks"), &git));
        assert!(!is_own(&git.join("others"), &git));
        // Neither exists.
        let gone = top.path().join("gone");
        assert!(!is_own(&gone.join("hooks"), &gone));
    }
}
