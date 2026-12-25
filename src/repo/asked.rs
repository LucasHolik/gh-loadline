//! Works out what a path that somebody typed means in the repository.

use std::env;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

use crate::text::excerpt;

use super::{DiscoverError, FilePath, Place, ReadError, Repo, is_on_network, path_to_bytes};

/// A path that somebody asked about. Nothing needs to exist there.
#[derive(Debug, PartialEq)]
pub struct Asked {
    /// Its path from the top as it was typed, so it may go through symlinks. The
    /// top itself is empty. Letters have the case that they have on disk, on
    /// systems where it makes no difference.
    pub path: FilePath,
    /// The path of the same thing without symlinks. Nothing if they lead out of the
    /// repository, or nowhere.
    pub real: Option<FilePath>,
    pub is_folder: bool,
    pub exists: bool,
    /// The folder that the path was taken from, if Git ran Loadline, because the person
    /// may have been in another one. The top itself is empty. See
    /// `Repo::folder_of_alias`.
    pub taken_from: Option<FilePath>,
    /// Its path from the folder where somebody ran an alias of Git, if nothing is there
    /// and it was taken from the current folder instead.
    pub passed_over: Option<FilePath>,
}

impl Repo {
    /// Finds what a path means, given in full or from the folder where somebody typed
    /// it. Nothing if it is outside the repository.
    ///
    /// That is the current folder, unless Git ran Loadline as an alias. Git gives other
    /// programs the same variable, such as some hooks, and nothing tells them apart. So
    /// if there is only something at the path from the current folder, that is meant.
    pub fn find_asked(&self, typed: &Path) -> Result<Option<Asked>, DiscoverError> {
        // Even looking would contact a server.
        if is_on_network(typed) && !is_on_network(&self.root) {
            return Ok(None);
        }
        let here = env::current_dir()
            .and_then(|folder| folder.canonicalize())
            .map_err(|error| DiscoverError::Io("find the current folder", error))?;
        let folder = self.folder_of_alias(&here).filter(|_| typed.is_relative());
        let Some(folder) = folder else {
            return Ok(self.find_from(here, typed));
        };
        let there = self.find_from(self.root.join(&folder), typed);
        // A file that was deleted or left out is still one that can be asked about.
        let is_known = |own: &Asked| {
            let path = own.real.as_ref().unwrap_or(&own.path).as_ref();
            own.exists || self.deleted.iter().any(|gone| gone.starts_with(path))
        };
        let passed_over = match there {
            Some(there) if !is_known(&there) => Some(there),
            there => return Ok(there.map(|own| own.from(&folder))),
        };
        let here = self.find_from(here, typed).filter(is_known);
        Ok(match here {
            Some(here) => Some(Asked {
                passed_over: passed_over.map(|own| own.path),
                ..here
            }),
            None => passed_over.map(|own| own.from(&folder)),
        })
    }

    /// The folder where somebody ran an alias such as `!loadline`, from the top (E-103).
    /// Git runs such an alias from the top, with that folder in GIT_PREFIX. Nothing if
    /// the current folder is the one that counts. Empty, for the top, if Git ran Loadline
    /// but not as an alias.
    ///
    /// Hooks and other programs that Git runs get the variable too, and they mean paths
    /// from the top. Other variables give some of them away. The rest look like an alias:
    /// `rebase -i -x`, `bisect run`, and hooks such as `pre-rebase`, `pre-push` and
    /// `post-checkout` (D-042). The variable may also be left over from a program that
    /// somebody started through an alias, and then the current folder is often not the
    /// top.
    fn folder_of_alias(&self, here: &Path) -> Option<PathBuf> {
        let folder = PathBuf::from(env::var_os("GIT_PREFIX")?);
        if here != self.root || folder.as_os_str().is_empty() {
            return None;
        }
        let is_plain = |part| matches!(part, Component::Normal(_));
        let is_set = |name| env::var_os(name).is_some();
        // The first is set by commits and merges for their hooks, the second by merges,
        // and the third has this value during a rebase, unless it is interactive.
        let is_other_program = is_set("GIT_INDEX_FILE")
            || is_set("GIT_REFLOG_ACTION")
            || env::var_os("GIT_SEQUENCE_EDITOR").is_some_and(|own| own == ":");
        if is_other_program || !folder.components().all(is_plain) {
            return Some(PathBuf::new());
        }
        // Following it also makes sure that it is a folder in this repository.
        let real = self.locate_folder(&folder).ok().flatten();
        Some(real.map(|own| own.as_ref().to_owned()).unwrap_or_default())
    }

    /// Finds what a path means from this folder, which must be canonical.
    fn find_from(&self, folder: PathBuf, typed: &Path) -> Option<Asked> {
        let mut full = folder;
        for part in typed.components() {
            match part {
                Component::CurDir => {}
                Component::ParentDir => {
                    // As for the system, this is the parent of what a link leads to.
                    full = full.canonicalize().unwrap_or(full);
                    full.pop();
                }
                part => full.push(part),
            }
        }
        let path = self.path_from_the_top(&full)?;

        let found = self.follow(&path).map_err(|error| match error {
            // Nothing can have a name that is too long.
            ReadError::Io(error) if error.kind() == io::ErrorKind::InvalidFilename => {
                ReadError::Missing
            }
            error => error,
        });
        let (real, is_folder, exists) = match found {
            Ok(Place::File(real)) => (Some(real), false, true),
            Ok(Place::Folder(real)) => (Some(real), true, true),
            Err(ReadError::Missing) => {
                let real = resolve_existing(&self.root.join(&path))
                    .and_then(|real| Some(real.strip_prefix(&self.root).ok()?.to_owned()));
                let own = real.as_ref().unwrap_or(&path);
                let is_folder = ends_as_folder(typed)
                    || self
                        .deleted
                        .iter()
                        .any(|gone| gone != own && gone.starts_with(own));
                (real, is_folder, false)
            }
            // Only the path itself is known.
            Err(_) => (None, self.root.join(&path).is_dir(), true),
        };
        let has_link = || {
            let mut parts = path.ancestors();
            parts.any(|part| self.root.join(part).is_symlink())
        };
        let path = match &real {
            Some(real) if differs_in_case(&path, real) && !has_link() => real,
            _ => &path,
        };
        Some(Asked {
            path: FilePath::from_the_top(path),
            real: real.as_deref().map(FilePath::from_the_top),
            is_folder,
            exists,
            taken_from: None,
            passed_over: None,
        })
    }

    /// Turns a full path without `..` into one from the top. Nothing if it is
    /// outside.
    fn path_from_the_top(&self, full: &Path) -> Option<PathBuf> {
        if let Ok(path) = full.strip_prefix(&self.root) {
            return Some(path.to_owned());
        }
        // A symlink above the repository may lead to it, or the letters may differ
        // in case.
        let mut folders: Vec<_> = full.ancestors().collect();
        folders.reverse();
        let real = folders
            .into_iter()
            .map(|folder| (folder, folder.canonicalize()));
        for (folder, real) in real {
            let Ok(real) = real else {
                break;
            };
            if real == self.root {
                return Some(full.strip_prefix(folder).ok()?.to_owned());
            }
        }
        // Or it may lead to something inside.
        let real = resolve_existing(full)?;
        Some(real.strip_prefix(&self.root).ok()?.to_owned())
    }
}

impl Asked {
    fn from(self, folder: &Path) -> Self {
        Self {
            taken_from: Some(FilePath::from_the_top(folder)),
            ..self
        }
    }

    /// The error for a command that needs a file, such as "the log", if nothing is at the
    /// path. Safe to print.
    pub fn explain_absence(&self, typed: &Path, file: &str) -> String {
        let shown = excerpt(&typed.to_string_lossy());
        match &self.taken_from {
            None => {
                format!("{shown} does not exist. Write the path of {file} from the current folder.")
            }
            Some(folder) if folder.as_ref().as_os_str().is_empty() => format!(
                "{shown} does not exist. It was looked up from the top of the repository. Write \
                 the path of {file} from there."
            ),
            Some(folder) => format!(
                "{shown} does not exist. It was looked up from {folder}, the folder where Git was \
                 run. Write the path of {file} from there."
            ),
        }
    }
}

/// Follows the symlinks in as much of a full path as exists.
fn resolve_existing(full: &Path) -> Option<PathBuf> {
    let exists = |part: &&Path| fs::metadata(part).is_ok();
    let start = full.ancestors().find(exists)?;
    let rest = full.strip_prefix(start).ok()?;
    let start = start.canonicalize().ok()?;
    // Joining nothing would add a slash.
    Some(if rest.as_os_str().is_empty() {
        start
    } else {
        start.join(rest)
    })
}

/// Whether a path was typed as that of a folder, such as `src/new/`.
fn ends_as_folder(typed: &Path) -> bool {
    if typed.components().next_back() == Some(Component::ParentDir) {
        return true;
    }
    let bytes = path_to_bytes(typed).unwrap_or_default();
    // `src/new/.` is the same.
    let last = bytes.strip_suffix(b".").unwrap_or(bytes).last();
    last.is_some_and(|&last| std::path::is_separator(char::from(last)))
}

pub(super) fn differs_in_case(one: &Path, other: &Path) -> bool {
    let lower = |path: &Path| path.to_string_lossy().to_lowercase();
    one != other && lower(one) == lower(other)
}
