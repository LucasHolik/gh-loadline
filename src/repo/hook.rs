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
        if place.shared.is_some() || !matches!(place.found, Hook::Missing) {
            let path = place.path;
            return Err(format!(
                "Something else has changed {path} or its folder just now. Try again."
            ));
        }
        let is_new = match fs::create_dir(&folder) {
            Ok(()) => true,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => false,
            Err(error) => return Err(cannot_create(&place.path, &error)),
        };
        create(&folder.join(NAME), text).map_err(|error| {
            if is_new {
                let _ = fs::remove_dir(&folder);
            }
            cannot_create(&place.path, &error)
        })
    }

    /// Also gives the folder.
    fn look_at_hook(&self) -> Result<(HookPlace, PathBuf), String> {
        let chosen = chosen_folder()?;
        // Git finds no path for a setting that is empty.
        let folder = match &chosen {
            Some(chosen) if chosen.is_empty() => PathBuf::new(),
            _ => hooks_folder()?,
        };
        let kind = match folder.symlink_metadata() {
            _ if is_on_network(&folder) => None,
            Ok(kind) => Some(kind),
            Err(error) if is_absent(&error) => None,
            Err(error) => {
                let folder = self.show(&folder);
                let error = printable(&error.to_string());
                return Err(format!(
                    "{folder}, where Git looks for hooks, cannot be looked at: {error}. Check its \
                     permissions, then try again."
                ));
            }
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
        let (name, found) = if is_folder && !is_on_network(&folder) {
            self.find_hook(&folder)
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
    fn find_hook(&self, folder: &Path) -> (&'static str, Hook) {
        for name in [NAME, PROGRAM] {
            let path = folder.join(name);
            let link = match path.symlink_metadata() {
                Err(error) if is_absent(&error) => continue,
                found => found.is_ok_and(|kind| kind.is_symlink()),
            };
            let Some(metadata) = fs::metadata(&path).ok().filter(|kind| kind.is_file()) else {
                return (name, Hook::NotAFile);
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
            return (name, Hook::File { text, is_run });
        }
        (NAME, Hook::Missing)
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

/// The folder where Git looks for hooks. It need not exist.
fn hooks_folder() -> Result<PathBuf, String> {
    // With `--path-format=absolute`, Git would follow symlinks, and nobody would know that
    // the folder is one.
    let output = run(git_with_its_hooks().args(["rev-parse", "--git-path", "hooks"]))?;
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

fn cannot_create(path: &str, error: &io::Error) -> String {
    let error = printable(&error.to_string());
    format!(
        "{path} could not be created: {error}. Check that the disk has room and that you may \
         write there, then try again."
    )
}

/// Creates an executable file, or leaves nothing behind.
fn create(path: &Path, text: &str) -> io::Result<()> {
    // This never follows a symlink, not even one that leads nowhere.
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    // It is executable only once it is whole, because Git ignores it until then.
    let filled = file
        .write_all(text.as_bytes())
        .and_then(|()| make_executable(&file));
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
