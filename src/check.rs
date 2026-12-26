//! The `check` command: is every file that has a limit small enough, and is every
//! record as it should be?

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::fmt;
use std::iter;
use std::path::Path;

use crate::baseline::{self, Review};
use crate::config::{self, BASELINE_FILE, Config, Limit};
use crate::conflicts;
use crate::findings::{Finding, Findings, Kind, Severity};
use crate::imports::{Imports, Load, NotCounted, Reason};
use crate::json::{self, Value};
use crate::measure::{self, Measured};
use crate::records::Records;
use crate::references;
use crate::repeats::{self, Over};
use crate::repo::{FilePath, ReadError, Repo};
use crate::text::{count, list, list_in_words, mebibytes, printable, thousands};
use crate::tokens;

/// A Markdown file without a limit gets a note if it has more tokens than this:
/// the most that Claude Code's tool for reading files returned at once. In real
/// repositories, a much lower number names files in most of them (D-024).
const LARGE_FILE_TOKENS: usize = 25_000;

/// What a check found. Displays as the text to print.
pub struct Report {
    findings: Findings,
    /// Every file that was measured, in the order of their paths.
    files: Vec<Measured>,
    binary_files_skipped: usize,
    /// How many entries of the baseline can be lowered.
    lowerable: usize,
    /// Why no file has a limit, if none has.
    why_nothing: String,
    /// Whether warnings fail the check too.
    strict: bool,
}

/// Something to report. What to say about some depends on what else is found.
enum Found {
    Finding(Finding),
    NotCounted(NotCounted),
    OverLimit(OverLimit),
}

/// A file that is over its limit, and what to say about it.
struct OverLimit {
    file: Measured,
    /// The tokens in the file itself.
    own: usize,
    message: String,
    next_step: &'static str,
}

/// Checks every file in the repository that has a limit, and adds what was found
/// about its records, and about links and citations. With `strict`, warnings fail
/// the check.
pub fn run(repo: &Repo, config: &Config, records: &Records, strict: bool) -> Report {
    let mut report = Report {
        findings: Findings::default(),
        files: Vec::new(),
        binary_files_skipped: 0,
        lowerable: 0,
        why_nothing: measure::why_nothing(config),
        strict,
    };
    for finding in config.findings() {
        report.findings.add(finding.clone());
    }
    let mut imports = Imports::new(repo);
    let mut found = Vec::new();
    let mut in_conflict = Vec::new();
    // The files that the report already covers, although they have no limit.
    let mut imported = HashSet::new();
    for (path, limit, load) in measure::all(repo, config, records, &mut imports) {
        let mut load = match load {
            Ok(Some(load)) => load,
            Ok(None) => {
                report.binary_files_skipped += 1;
                continue;
            }
            Err(error) => {
                found.extend(cannot_measure(&path, &error).map(Found::Finding));
                continue;
            }
        };
        imported.extend(load.files.iter().map(|(path, _)| path.clone()));
        imported.extend(load.too_large.iter().cloned());
        in_conflict.append(&mut load.conflicts);
        // Otherwise the size is unknown, so it is not given as if it were. A
        // finding says so, and fails the check.
        let is_size_known = load.too_large.is_empty();
        let measured = Measured::new(config, records, path, limit, &load);
        let is_over = measured.is_over() && !measured.is_excused();
        let over = is_over.then(|| over_limit(measured.clone(), &mut load));
        found.extend(load.not_counted.into_iter().map(Found::NotCounted));
        found.extend(over.map(Found::OverLimit));
        if is_size_known {
            report.files.push(measured);
        }
    }
    // They come first, because they may be the reason for much of what follows.
    for finding in conflicts::check(repo, records, in_conflict) {
        report.findings.add(finding);
    }
    let review = baseline::review(repo, config, records, &mut imports, &report.files);
    let renamed = review.as_ref().map(Review::renamed).unwrap_or_default();
    add_found(&mut report.findings, repo, &imports, found, &renamed);
    let entries = review.as_ref().map(Review::findings);
    for finding in entries.into_iter().flatten() {
        report.findings.add(finding);
    }
    report.lowerable = review.map_or(0, |review| review.count_lowerable());
    for finding in records.findings() {
        report.findings.add(finding.clone());
    }
    for finding in references::check(repo, config, records) {
        report.findings.add(finding);
    }
    for warning in repo.git_warnings() {
        report.findings.add(Finding::new(
            Kind::GitWarning,
            format!("Git gave a warning when it listed the files of this repository: {warning}"),
            "Fix what it reports. Until then, files that Git left out because of it are not \
             checked.",
        ));
    }
    let limit_for = |path: &FilePath| measure::limit_for(config, records, path);
    add_large_files(&mut report.findings, repo, limit_for, &imported);
    report
}

/// Adds what was found about files with a limit, in the same order. Two things
/// need all of it. A file gets no error of its own if that of another covers it.
/// And Git is asked only once about the files that do not exist. `renamed` has more to
/// say about some that are over their limits.
fn add_found(
    findings: &mut Findings,
    repo: &Repo,
    imports: &Imports,
    found: Vec<Found>,
    renamed: &HashMap<&FilePath, String>,
) {
    let mut over = Vec::new();
    let mut missing = Vec::new();
    for item in &found {
        match item {
            Found::OverLimit(item) => over.push(Over {
                path: &item.file.path,
                own: item.own,
                tokens: item.file.tokens,
                limit: item.file.limit,
                allowed: item.file.baseline.unwrap_or(item.file.limit),
            }),
            Found::NotCounted(NotCounted {
                reason: Reason::Missing(path),
                ..
            }) => missing.push(path.as_path()),
            _ => {}
        }
    }
    let covered_by = repeats::find(repo, imports, &over);
    let mut covers = vec![Vec::new(); over.len()];
    for (file, other) in over.iter().zip(&covered_by) {
        if let Some(other) = *other {
            covers[other].push(file.path.clone());
        }
    }
    let mut covers = covered_by.iter().zip(covers);
    let mut are_ignored = repo.are_ignored(&missing).into_iter();

    for item in found {
        match item {
            Found::Finding(finding) => findings.add(finding),
            Found::NotCounted(left_out) => {
                let is_missing = matches!(left_out.reason, Reason::Missing(_));
                let is_ignored = is_missing && are_ignored.next() == Some(true);
                findings.add(not_counted(&left_out, is_ignored));
            }
            Found::OverLimit(item) => {
                if let Some((None, others)) = covers.next() {
                    findings.add(item.into_finding(&others, renamed));
                }
            }
        }
    }
}

/// Describes a file that is over its limit, and what to cut. If it loads files
/// that are too large to read, what was counted is enough to be over.
fn over_limit(file: Measured, load: &mut Load) -> OverLimit {
    let own = load.files[0].1;
    let limit = thousands(file.limit);
    let without = |counted| {
        let rest = thousands(file.tokens - counted);
        let counted = thousands(counted);
        format!("{counted} without the {rest} of its frontmatter that do not count, ")
    };
    let over = match file.baseline {
        Some(most) => format!(
            "{}more than the {} that it may have in {BASELINE_FILE}, and over the limit of {limit}",
            file.counted().map(without).unwrap_or_default(),
            thousands(most)
        ),
        None => format!("over the limit of {limit}"),
    };
    let mut message = if load.too_large.is_empty() {
        format!("{} is {}, {over} (estimated).", file.path, file.size())
    } else {
        format!(
            "{} is at least {}, {over} (estimated, without what is too large to read).",
            file.path,
            count(file.tokens, "token")
        )
    };
    let next_step = if file.imports == 0 {
        "Shorten it, or move detail that is not needed for every task into other files and mention \
         them by path."
    } else {
        let parts = &mut load.files;
        parts.sort_by_key(|&(_, tokens)| Reverse(tokens));
        let largest = list(parts, |(path, tokens)| {
            format!("{path} {}", count(*tokens, "token"))
        });
        message.push_str(&format!(" It loads {largest}."));
        "Shorten them, or put backticks around the path of an import that is not needed for every \
         task, so that agents open it only when they need it."
    };
    OverLimit {
        file,
        own,
        message,
        next_step,
    }
}

impl OverLimit {
    /// The error, which also covers other files that load this one.
    fn into_finding(self, others: &[FilePath], renamed: &HashMap<&FilePath, String>) -> Finding {
        let mut message = self.message;
        if !others.is_empty() {
            let names = list_in_words(others, FilePath::to_string);
            let verb = if others.len() == 1 { "loads" } else { "load" };
            message.push_str(&format!(" {names} {verb} it too."));
        }
        let (kind, mut next_step) = match self.file.baseline {
            Some(_) => (
                Kind::FileOverBaseline,
                format!("{} Do not raise the number instead.", self.next_step),
            ),
            None => (Kind::FileOverLimit, self.next_step.to_owned()),
        };
        for path in iter::once(&self.file.path).chain(others) {
            if let Some(advice) = renamed.get(path) {
                next_step = format!("{next_step} {advice}");
            }
        }
        Finding::new(kind, message, next_step)
            .in_file(self.file.path.exact())
            .also_loaded_by(others.iter().map(|path| path.exact().into()).collect())
    }
}

/// Says why an import was not counted, and what to do about it.
fn not_counted(left_out: &NotCounted, is_ignored: bool) -> Finding {
    let (kind, reason, next_step) = match &left_out.reason {
        Reason::Missing(_) if is_ignored => (
            Kind::ImportIgnored,
            "the file does not exist here, and Git ignores it".to_owned(),
            "It may exist on other machines, where agents load more than the size shown.",
        ),
        Reason::Missing(_) => (
            Kind::ImportMissing,
            "the file does not exist".to_owned(),
            "Correct the path, or put backticks around it if it is not an import.",
        ),
        Reason::BrokenLink => (
            Kind::ImportBrokenLink,
            "it leads to a symlink whose target does not exist".to_owned(),
            "Correct the link or remove the import.",
        ),
        Reason::Backslash => (
            Kind::ImportBackslash,
            "agents do not follow a path with a backslash, except before a space".to_owned(),
            "Use forward slashes.",
        ),
        Reason::Home => (
            Kind::ImportFromHome,
            "it is in the home folder, and Loadline reads only this repository".to_owned(),
            "Agents that load it use more than the size shown.",
        ),
        Reason::Outside { by_relative_path } => (
            Kind::ImportFromOutside,
            "it is outside this repository, where Loadline never reads".to_owned(),
            if *by_relative_path {
                "Agents that load it use more than the size shown. If the file should be inside \
                 this repository, correct the path."
            } else {
                "Agents that load it use more than the size shown."
            },
        ),
        Reason::TooDeep { entry, most } => (
            Kind::ImportTooDeep,
            format!(
                "it is {} imports away from {entry}, and agents follow only {most}",
                most + 1
            ),
            "Import it from a file nearer to that one if agents need it. Otherwise, put backticks \
             around its path.",
        ),
        Reason::Binary => (
            Kind::ImportBinary,
            "it is a binary file".to_owned(),
            "Remove the @ to only mention it.",
        ),
        Reason::TooLarge { entry, explanation } => (
            Kind::ImportTooLargeToRead,
            format!("{explanation}, so the size of {entry} is unknown"),
            "Shorten it, or put backticks around its path, so that agents open it only when they \
             need it.",
        ),
        Reason::NotAFile => (
            Kind::ImportNotAFile,
            "it is not a regular file".to_owned(),
            "Replace it with a file or remove the import.",
        ),
        Reason::Unreadable(error) => (
            Kind::ImportUnreadable,
            format!("it cannot be read: {}", printable(error)),
            "Check the file and its permissions.",
        ),
    };
    let message = format!(
        "{} imports @{}, which is not counted: {reason}.",
        left_out.file,
        printable(&left_out.import)
    );
    Finding::new(kind, message, next_step)
        .in_file(left_out.file.exact())
        .about_import(&left_out.import)
}

/// Describes a file whose limit cannot be enforced, or nothing if it is a link
/// to a folder, or was deleted a moment ago.
fn cannot_measure(path: &FilePath, error: &ReadError) -> Option<Finding> {
    let kind = match error {
        ReadError::Missing | ReadError::Folder => return None,
        ReadError::TooLarge { .. } => Kind::FileTooLargeToRead,
        _ => Kind::FileUnreadable,
    };
    let (reason, next_step) = error.explain();
    let message = format!("{path} cannot be measured: {reason}.");
    Some(Finding::new(kind, message, next_step).in_file(path.exact()))
}

/// Notes the largest Markdown files that nothing limits, because an agent that
/// opens one has to load a lot. Those that cannot be read are left out.
fn add_large_files(
    findings: &mut Findings,
    repo: &Repo,
    limit_for: impl Fn(&FilePath) -> Option<Limit>,
    imported: &HashSet<FilePath>,
) {
    // A character has at least one byte, so a smaller file cannot have enough
    // tokens, and need not be read.
    let fewest_bytes = (LARGE_FILE_TOKENS * tokens::CHARACTERS_PER_TOKEN) as u64;
    let mut large: Vec<_> = repo
        .files()
        .iter()
        .filter(|path| path.is_markdown() && limit_for(path).is_none())
        .filter(|path| repo.size(path).is_ok_and(|bytes| bytes > fewest_bytes))
        .filter_map(|path| Some((path, repo.locate(path).ok()?)))
        .filter(|(_, file)| !is_changelog(file))
        .collect();
    if large.is_empty() {
        return;
    }
    // Two paths may lead to one file. If it has a limit under another path, it
    // is covered. Otherwise its own path is the best one to name.
    large.sort_by_key(|(path, file)| *path != file);
    let mut covered: HashSet<FilePath> = repo
        .files()
        .iter()
        .filter(|path| limit_for(path).is_some())
        .filter_map(|path| repo.locate(path).ok())
        .collect();
    let mut sizes: Vec<_> = large
        .into_iter()
        .filter(|(_, file)| !imported.contains(file) && covered.insert(file.clone()))
        .filter_map(|(path, _)| Some((path, large_size(repo, path)?)))
        .collect();
    if sizes.is_empty() {
        return;
    }
    sizes.sort_by_key(|&(path, (size, _))| (Reverse(size), path));

    let next_step = |file| {
        format!(
            "Split {file} into smaller files, so that agents open only the part they need, or set \
             a limit for {file} in {}.",
            config::FILE
        )
    };
    let line = format!(
        "{} without a limit {} over {} tokens (estimated): {}. {}",
        count(sizes.len(), "Markdown file"),
        if sizes.len() == 1 { "has" } else { "have" },
        thousands(LARGE_FILE_TOKENS),
        list(&sizes, |(path, (_, size))| format!("{path} {size}")),
        next_step(if sizes.len() == 1 { "it" } else { "each" }),
    );
    let each = sizes.iter().map(|(path, (_, size))| {
        let message = format!("{path} is large, at {size} (estimated), and has no limit.");
        Finding::new(Kind::LargeFile, message, next_step("it")).in_file(path.exact())
    });
    findings.add_group(Kind::LargeFile, line, each.collect());
}

/// The size of a text file with many tokens, as a number to sort by and as text.
/// Nothing for any other file.
fn large_size(repo: &Repo, path: &FilePath) -> Option<(u64, String)> {
    match repo.read(path) {
        Ok(contents) if !tokens::is_binary(&contents) => {
            let tokens = tokens::estimate(&contents);
            (tokens > LARGE_FILE_TOKENS).then(|| (tokens as u64, count(tokens, "token")))
        }
        // It has more bytes than any file that was read has tokens.
        Err(ReadError::TooLarge {
            bytes,
            is_binary: false,
        }) => Some((bytes, mebibytes(bytes))),
        _ => None,
    }
}

/// Whether a file is a record of changes, by its own name or that of a folder it
/// is in. Those are meant to grow, and agents search them rather than read them
/// (D-024).
pub fn is_changelog(path: impl AsRef<Path>) -> bool {
    let is_record =
        |name: &str| name.starts_with("changelog") || ["releases", "release-notes"].contains(&name);
    let lower = |name: &OsStr| name.to_string_lossy().to_ascii_lowercase();
    let path = path.as_ref();
    let stem = path.file_stem().map(lower).unwrap_or_default();
    // A folder with one of these names often holds something else.
    let is_named = is_record(&stem) || ["changes", "history", "news"].contains(&&*stem);
    let mut folders = path.parent().into_iter().flatten();
    is_named || folders.any(|folder| is_record(&lower(folder)))
}

impl Report {
    pub fn passed(&self) -> bool {
        self.findings.count(Severity::Error) == 0 && self.failing_warnings() == 0
    }

    /// What this check found that an earlier one did not. See `Findings::since`.
    pub fn since<'f>(
        &'f self,
        before: &'f Self,
        renamed: Option<(&'f str, &'f str)>,
    ) -> Vec<&'f Finding> {
        self.findings.since(&before.findings, renamed)
    }

    pub fn findings(&self) -> impl Iterator<Item = &Finding> {
        self.findings.all()
    }

    /// Every file whose size is known, in the order of their paths.
    pub fn files(&self) -> &[Measured] {
        &self.files
    }

    /// How many warnings fail the check.
    fn failing_warnings(&self) -> usize {
        if self.strict {
            self.findings.count(Severity::Warning)
        } else {
            0
        }
    }

    /// The report for `--json`. It has every finding and file, unlike the text.
    pub fn to_json(&self) -> Value {
        let files = self.files.iter().map(Measured::to_json);
        json::document(
            if self.passed() { "passed" } else { "failed" },
            vec![
                ("findings", self.findings.to_json()),
                ("files", Value::List(files.collect())),
                (
                    "binary_files_skipped",
                    Value::Number(self.binary_files_skipped),
                ),
            ],
        )
    }

    /// How many files are over their limits, but no larger than the baseline allows.
    /// Every run says so, so that nobody forgets them.
    fn explain_baseline(&self) -> Option<String> {
        let files = self.files.iter().filter(|own| own.is_excused()).count();
        (files > 0).then(|| {
            let lowerable = match self.lowerable {
                0 => String::new(),
                own => format!(
                    ", {} of which `loadline baseline` can lower",
                    thousands(own)
                ),
            };
            format!("{} in the baseline{lowerable}", count(files, "file"))
        })
    }

    /// Files that are not over their limits, nearest to them first.
    fn within_limit(&self) -> Vec<&Measured> {
        let files = self.files.iter();
        let mut within: Vec<_> = files.filter(|file| !file.is_over()).collect();
        within.sort_by(|a, b| a.compare_share(b));
        within
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.findings)?;
        // If so, each file has to be named with its own.
        let limits_differ = self
            .files
            .windows(2)
            .any(|pair| pair[0].limit != pair[1].limit);
        let files = self.within_limit();
        let within_limit = list(&files, |file| {
            let size = if limits_differ {
                file.size_and_limit()
            } else {
                file.size()
            };
            format!("{} {size}", file.path)
        });
        let in_baseline = self.explain_baseline();
        let skipped = (self.binary_files_skipped > 0).then(|| {
            let files = count(self.binary_files_skipped, "binary file");
            format!("{files} skipped")
        });
        if !self.passed() {
            let mut reasons = Vec::new();
            let problems = self.findings.count(Severity::Error);
            if problems > 0 {
                reasons.push(count(problems, "problem"));
            }
            let warnings = self.failing_warnings();
            if warnings > 0 {
                reasons.push(format!("{} (--strict)", count(warnings, "warning")));
            }
            write!(f, "failed: {}", reasons.join(" and "))?;
            if !within_limit.is_empty() {
                let limit = if limits_differ {
                    "their limits"
                } else {
                    "the limit"
                };
                write!(f, ", within {limit}: {within_limit}")?;
            }
            let details: Vec<_> = [in_baseline, skipped].into_iter().flatten().collect();
            if details.is_empty() {
                return Ok(());
            }
            return write!(f, " ({})", details.join(", "));
        }
        let mut details = Vec::new();
        match files.first() {
            None if in_baseline.is_some() => {
                write!(f, "ok: every file with a limit is in the baseline")?;
                details.push("estimated".to_owned());
            }
            None => {
                write!(f, "ok: nothing to check, because {}", self.why_nothing)?;
                details.push("files that Git ignores are not checked".to_owned());
            }
            Some(file) => {
                write!(f, "ok: {within_limit}")?;
                if !limits_differ {
                    details.push(format!("limit {}", thousands(file.limit)));
                }
                details.push("estimated".to_owned());
            }
        }
        details.extend([in_baseline, skipped].into_iter().flatten());
        write!(f, " ({})", details.join(", "))
    }
}
