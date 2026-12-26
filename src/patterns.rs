//! Matches files with the paths and globs that people write in `loadline.toml` and
//! in the `paths` of records. Only this module knows the rules of D-017, and that
//! `globset` does the matching.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use globset::{GlobBuilder, GlobSet};

/// The most bytes in one pattern. A longer one is a mistake, and might take too
/// much memory.
const LONGEST: usize = 4_096;

/// Patterns that have passed `check`, ready to match many files.
///
/// Thousands of globs in one set are slow. But most differ only in the folder that
/// they start with, so that is looked up, and only what follows it is a glob.
#[derive(Default)]
pub struct Patterns {
    /// The positions of the patterns without a wildcard.
    exact: HashMap<PathBuf, Vec<usize>>,
    /// For each folder before a wildcard, the positions of what may follow it in
    /// `sets`, each with that of the whole pattern.
    folders: HashMap<PathBuf, HashMap<usize, Vec<usize>>>,
    /// Each with the position of its first glob. There are several only if one
    /// would be too large.
    sets: Vec<(usize, GlobSet)>,
    specificities: Vec<Specificity>,
}

/// How closely a pattern describes the files that it matches. The more specific
/// one is greater.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Specificity {
    kind: Kind,
    /// How many characters are not wildcards.
    literals: usize,
}

/// What a pattern says about the files it matches, least specific first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    /// Their folder, or part of their name.
    Glob,
    /// Their whole name, as in `**/AGENTS.md`.
    NamedGlob,
    Path,
}

impl Patterns {
    /// Prepares patterns that have passed `check`. The error is a problem with all
    /// of them together, and safe to print.
    pub fn new<'p>(patterns: impl IntoIterator<Item = &'p str>) -> Result<Self, String> {
        let mut exact: HashMap<PathBuf, Vec<usize>> = HashMap::new();
        let mut folders: HashMap<PathBuf, HashMap<usize, Vec<usize>>> = HashMap::new();
        let mut specificities = Vec::new();
        let mut globs = Vec::new();
        let mut known = HashMap::new();
        for (position, pattern) in patterns.into_iter().enumerate() {
            specificities.push(Specificity::of(pattern));
            let (start, rest) = split(pattern);
            if rest.is_empty() {
                exact.entry(start.into()).or_default().push(position);
                continue;
            }
            let index = match known.get(rest) {
                Some(&index) => index,
                None => {
                    // Brackets are common in file names, as in `app/[id]/page.md`.
                    let glob = GlobBuilder::new(&rest.replace('[', "\\["))
                        .literal_separator(true)
                        .backslash_escape(true)
                        .build();
                    globs.push(glob.map_err(|error| error.kind().to_string())?);
                    known.insert(rest, globs.len() - 1);
                    globs.len() - 1
                }
            };
            let folder = folders.entry(start.into()).or_default();
            folder.entry(index).or_default().push(position);
        }
        let mut sets = Vec::new();
        let mut start = 0;
        let mut length = globs.len();
        while start < globs.len() {
            let end = globs.len().min(start + length);
            match GlobSet::new(&globs[start..end]) {
                Ok(set) => {
                    sets.push((start, set));
                    start = end;
                }
                // One set has a largest size, so very many globs need several.
                Err(_) if length > 1 => length = length.div_ceil(2),
                Err(error) => return Err(error.kind().to_string()),
            }
        }
        Ok(Self {
            exact,
            folders,
            sets,
            specificities,
        })
    }

    /// The patterns that match a file, given its path from the top, by their
    /// position and in that order. Nothing needs to exist there.
    pub fn matching(&self, path: impl AsRef<Path>) -> Vec<(usize, Specificity)> {
        let path = path.as_ref();
        let mut found = self.exact.get(path).cloned().unwrap_or_default();
        for folder in path.ancestors().skip(1) {
            let Some(own) = self.folders.get(folder) else {
                continue;
            };
            let Ok(rest) = path.strip_prefix(folder) else {
                continue;
            };
            for (start, set) in &self.sets {
                let matches = set.matches(rest).into_iter();
                let positions = matches.filter_map(|index| own.get(&(start + index)));
                found.extend(positions.flatten());
            }
        }
        self.with_specificities(found)
    }

    /// The patterns that can only match something in a folder, given its path from
    /// the top, in the same form. Nothing needs to exist there.
    pub fn inside(&self, folder: impl AsRef<Path>) -> Vec<(usize, Specificity)> {
        let folder = folder.as_ref();
        let exact = self
            .exact
            .iter()
            .filter(|(path, _)| path.starts_with(folder));
        let mut found: Vec<_> = exact.flat_map(|(_, own)| own).copied().collect();
        let globs = self
            .folders
            .iter()
            .filter(|(path, _)| path.starts_with(folder));
        found.extend(globs.flat_map(|(_, own)| own.values().flatten()));
        self.with_specificities(found)
    }

    fn with_specificities(&self, mut positions: Vec<usize>) -> Vec<(usize, Specificity)> {
        positions.sort_unstable();
        let positions = positions.into_iter();
        positions
            .map(|position| (position, self.specificities[position]))
            .collect()
    }
}

impl Specificity {
    fn of(pattern: &str) -> Self {
        let name = pattern.rsplit('/').next().unwrap_or(pattern);
        let kind = if !is_glob(pattern) {
            Kind::Path
        } else if !is_glob(name) {
            Kind::NamedGlob
        } else {
            Kind::Glob
        };
        let literals = pattern.chars().filter(|&character| character != '*');
        Self {
            kind,
            literals: literals.count(),
        }
    }

    /// Whether the pattern is the path of one file.
    pub fn is_exact(self) -> bool {
        self.kind == Kind::Path
    }
}

/// Whether a pattern that has passed `check` has a wildcard, and so is not simply
/// a path.
pub fn is_glob(pattern: &str) -> bool {
    pattern.contains('*')
}

/// Splits a pattern into the path that it starts with, without a wildcard, and the
/// rest. Either may be empty.
pub fn split(pattern: &str) -> (&str, &str) {
    let Some(wildcard) = pattern.find('*') else {
        return (pattern, "");
    };
    match pattern[..wildcard].rfind('/') {
        Some(slash) => (&pattern[..slash], &pattern[slash + 1..]),
        None => ("", pattern),
    }
}

/// Joins a folder, which may be the top, to what is in it, which may be nothing.
pub fn join(folder: &str, rest: &str) -> String {
    let slash = if folder.is_empty() || rest.is_empty() {
        ""
    } else {
        "/"
    };
    format!("{folder}{slash}{rest}")
}

/// What is wrong with a pattern. The problem continues a sentence that starts with
/// the pattern. Neither is safe to print.
#[derive(Debug, PartialEq)]
pub struct Mistake {
    pub problem: &'static str,
    pub next_step: String,
}

/// Finds mistakes in a path or glob that would make it match nothing, or something
/// other than it seems to.
pub fn check(pattern: &str) -> Result<(), Mistake> {
    let mistake = |problem, next_step: &str| {
        Err(Mistake {
            problem,
            next_step: next_step.to_owned(),
        })
    };
    if pattern.is_empty() {
        return mistake(
            "is an empty path.",
            "Write a path from the top of the repository, such as \"docs/plan.md\".",
        );
    }
    if pattern.len() > LONGEST {
        return mistake(
            "is too long for a path.",
            "Write a shorter one, with `*` or `**` in place of some of it.",
        );
    }
    if pattern.contains(|character: char| character == '\\' || character.is_control()) {
        return mistake(
            "has a backslash, or a control character that was made from one.",
            "Separate folders with forward slashes on every platform.",
        );
    }
    if pattern.contains(['{', '}']) {
        return mistake(
            "has a brace, which is not supported.",
            "Write one line for each choice, or `*` in place of a brace in a name.",
        );
    }
    if pattern.contains('?') {
        return mistake("has a `?`, which is not supported.", "Write `*` instead.");
    }
    if pattern.starts_with('/') {
        return mistake(
            "starts with a slash.",
            "Remove it. Every path starts from the top of the repository.",
        );
    }
    if let Some(folder) = pattern.strip_suffix('/') {
        let next_step = format!("Write \"{folder}/**\" for every file in that folder.");
        return mistake("ends with a slash.", &next_step);
    }
    for part in pattern.split('/') {
        match part {
            "" => return mistake("has two slashes in a row.", "Remove one."),
            "." => return mistake("has `.` as a folder.", "Remove the `./`."),
            ".." => {
                return mistake(
                    "has `..` as a folder.",
                    "Write the path from the top of the repository. Files outside it are never \
                     read.",
                );
            }
            part if part != "**" && part.contains("**") => {
                return mistake(
                    "has `**` next to other characters.",
                    "Use `**` only as a whole folder, as in \"docs/**/*.md\".",
                );
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn positions(patterns: &[&str], path: &str) -> Vec<usize> {
        let patterns = Patterns::new(patterns.iter().copied()).unwrap();
        let found = patterns.matching(path).into_iter();
        found.map(|(position, _)| position).collect()
    }

    #[test]
    fn every_pattern_that_matches_is_found() {
        let patterns = [
            "src/**",
            "src/*",
            "**/a.rs",
            "src/[id]/a.rs",
            "src",
            "SRC/**",
            "src/**",
            "src/[id]/a.rs",
            "**",
        ];
        assert_eq!(positions(&patterns, "src/[id]/a.rs"), [0, 2, 3, 6, 7, 8]);
        assert_eq!(positions(&patterns, "src/b.rs"), [0, 1, 6, 8]);
        assert_eq!(positions(&patterns, "a.rs"), [2, 8]);
        assert_eq!(positions(&patterns, "src/i/b.rs"), [0, 6, 8]);
        assert_eq!(positions(&patterns, "src"), [4, 8]);
        assert_eq!(positions(&["*/[id]/*"], "src/[id]/a.rs"), [0]);
        assert_eq!(positions(&["*/[id]/*"], "src/i/a.rs"), [0; 0]);
        assert_eq!(positions(&[], "a.rs"), [0; 0]);
    }

    #[test]
    fn patterns_for_what_is_in_a_folder_are_found_before_it_exists() {
        let patterns = [
            "src/a/**",
            "src/a/new.rs",
            "src/*.rs",
            "src/ab/x",
            "src/a",
            "**",
        ];
        let inside = |folder: &str| {
            let patterns = Patterns::new(patterns).unwrap();
            let found = patterns.inside(folder).into_iter();
            found.map(|(position, _)| position).collect::<Vec<_>>()
        };
        assert_eq!(inside("src/a"), [0, 1, 4]);
        assert_eq!(inside("src"), [0, 1, 2, 3, 4]);
        assert_eq!(inside(""), [0, 1, 2, 3, 4, 5]);
        assert_eq!(inside("src/a/b"), [0; 0]);
    }

    #[test]
    fn a_pattern_that_says_more_is_more_specific() {
        let order = [
            "**",
            "src/*",
            "packages/frontend/**",
            "**/a.rs",
            "web/**/a.rs",
            "a.rs",
            "src/a.rs",
        ];
        assert!(order.map(Specificity::of).is_sorted_by(|a, b| a < b));
        assert!(Specificity::of("a.rs").is_exact());
        assert!(!Specificity::of("**/a.rs").is_exact());
    }

    #[test]
    fn a_pattern_splits_before_the_part_with_a_wildcard() {
        for (pattern, parts) in [
            ("src/auth/**", ("src/auth", "**")),
            ("src/a*/b/*.rs", ("src", "a*/b/*.rs")),
            ("**/x.md", ("", "**/x.md")),
            ("*.md", ("", "*.md")),
            ("src/a.rs", ("src/a.rs", "")),
        ] {
            assert_eq!(split(pattern), parts);
        }
    }

    /// The patterns of a very large repository do not fit in one set.
    #[test]
    fn any_number_of_patterns_can_be_used() {
        let patterns: Vec<_> = (0..12_000)
            .map(|number| format!("packages/**/part-{number}/**/*test*"))
            .collect();
        let patterns = Patterns::new(patterns.iter().map(String::as_str)).unwrap();
        assert!(patterns.sets.len() > 1);
        for number in [0, 5_999, 11_999] {
            let found = patterns.matching(format!("packages/part-{number}/a/x_test.rs"));
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].0, number);
        }
    }

    #[test]
    fn the_longest_pattern_can_be_used() {
        for piece in ["*a", "*/", "é", "**/"] {
            let pattern = piece.repeat((LONGEST - 1) / piece.len()) + "x";
            assert_eq!(check(&pattern), Ok(()), "{piece}");
            let patterns = Patterns::new([&*pattern]);
            assert!(patterns.is_ok_and(|own| own.matching("x/y").is_empty()));
        }
        assert!(check(&"a".repeat(LONGEST + 1)).is_err());
    }
}
