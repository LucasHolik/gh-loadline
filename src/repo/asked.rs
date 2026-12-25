//! Works out what a path that somebody typed means in the repository.

use std::env;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};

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
}

impl Repo {
    /// Finds what a path means, given from the current folder or in full. Nothing
    /// if it is outside the repository.
    pub fn find_asked(&self, typed: &Path) -> Result<Option<Asked>, DiscoverError> {
        // Even looking would contact a server.
        if is_on_network(typed) && !is_on_network(&self.root) {
            return Ok(None);
        }
        let mut full = env::current_dir()
            .and_then(|folder| folder.canonicalize())
            .map_err(|error| DiscoverError::Io("find the current folder", error))?;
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
        let Some(path) = self.path_from_the_top(&full) else {
            return Ok(None);
        };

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
        Ok(Some(Asked {
            path: FilePath::from_the_top(path),
            real: real.as_deref().map(FilePath::from_the_top),
            is_folder,
            exists,
        }))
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
