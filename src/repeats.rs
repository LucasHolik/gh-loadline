//! Finds the files that are over their limits only because of another file that
//! is too, so that one text gets one error (D-025).

use std::cmp::Reverse;
use std::collections::HashMap;
use std::iter;

use crate::entry;
use crate::imports::Imports;
use crate::repo::{FilePath, Repo};

/// How many errors to try for one file. This bounds the work where a file loads
/// thousands of others that have one. A file that is not covered by any of the
/// first few gets an error of its own, which is never wrong.
const MOST_TRIED: usize = 10;

/// A file that is over its limit.
pub struct Over<'a> {
    pub path: &'a FilePath,
    /// The tokens in the file itself.
    pub own: usize,
    /// The tokens in everything that agents load for it, including itself.
    pub tokens: usize,
    pub limit: usize,
    /// The most tokens that give it no error, which the baseline may allow.
    pub allowed: usize,
}

/// Finds for each file the position of another whose error covers it, if there
/// is one. That error is about a file that this one is, or loads. Without that
/// file, this one would be within its limit, and it may have no fewer tokens. A
/// file that covers another is never covered itself.
pub fn find(repo: &Repo, imports: &Imports, files: &[Over]) -> Vec<Option<usize>> {
    let real: Vec<_> = files
        .iter()
        .map(|file| repo.locate(file.path).ok())
        .collect();
    let sizes: HashMap<_, _> = files.iter().map(|file| (file.path, file.tokens)).collect();
    let mut order: Vec<_> = (0..files.len()).collect();
    // A file comes after those that could cover it. They may have no more tokens,
    // and what they load is part of what it loads. Where both load the same,
    // because they import each other or one is a link, the best one to shorten
    // comes first: the file with the most text, then the real file. A link to a
    // file that is over too counts as that size, because Copilot's own file is
    // smaller than the file it leads to if that one has imports.
    order.sort_by_key(|&index| {
        let (file, real) = (&files[index], real[index].as_ref());
        let size = real.and_then(|real| sizes.get(real)).copied();
        (
            file.allowed,
            size.unwrap_or(file.tokens),
            Reverse(file.own),
            real != Some(file.path),
            file.path,
        )
    });

    let mut covered_by = vec![None; files.len()];
    // The files that have an error, by the path of the real file.
    let mut errors: HashMap<&FilePath, Vec<usize>> = HashMap::new();
    for index in order {
        let Some(real_path) = &real[index] else {
            continue;
        };
        let file = &files[index];
        let follows = entry::loads_imports(file.path);
        // Starts with the file itself.
        let imported = follows.then(|| imports.loaded(real_path, None).skip(1));
        let imported = imported.into_iter().flatten().map(|(path, _)| path);
        let loaded = iter::once(real_path).chain(imported);
        let is_covered_by = |other: usize| {
            if !follows {
                return true;
            }
            let mut rest = imports.loaded(real_path, real[other].as_ref());
            // Not if any of it could not be read, because it may be huge. This
            // stops as soon as the answer is known, which saves most of the work
            // where hundreds of files import each other.
            let within_limit = rest.try_fold(0, |sum, (_, tokens)| {
                Some(sum + tokens?).filter(|&sum| sum <= file.limit)
            });
            within_limit.is_some()
        };
        covered_by[index] = loaded
            .filter_map(|path| errors.get(path))
            .flatten()
            .copied()
            // No more can go than the other file loads. This is quick, and is all
            // that counts where that is only the file itself, as for Copilot.
            .filter(|&other| file.tokens <= file.limit.saturating_add(files[other].tokens))
            .take(MOST_TRIED)
            .find(|&other| is_covered_by(other));
        if covered_by[index].is_none() {
            errors.entry(real_path).or_default().push(index);
        }
    }
    covered_by
}
