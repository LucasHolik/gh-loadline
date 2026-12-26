//! Checks that what documents and code refer to exists: citations of records,
//! links, and the patterns in the `paths` of records.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;

use crate::citations::{Citation, Citations};
use crate::config::{Config, FILE as CONFIG_FILE, Group, IGNORE_KEY};
use crate::entry;
use crate::findings::{Finding, Kind};
use crate::frontmatter::Text;
use crate::links::{self, Missing, Reason, Target, Targets};
use crate::markdown::Markdown;
use crate::patterns::{self, Mistake, Patterns};
use crate::records::{Record, Records};
use crate::repo::{FilePath, ReadError, Repo};
use crate::text::{Lines, count, excerpt, list, list_in_words, printable};
use crate::tokens;

/// Finds everything that leads nowhere. Nothing, unless the config asks for
/// records to be checked (D-027).
pub fn check(repo: &Repo, config: &Config, records: &Records) -> Vec<Finding> {
    if config.record_limit().is_none() {
        return Vec::new();
    }
    let targets = Targets::new(repo);
    let mut found = check_patterns(repo, records, &targets);
    found.extend(check_files(repo, config, records, &targets));

    let missing: Vec<_> = found.iter().flat_map(Found::missing).collect();
    let mut reasons = targets.explain(&missing).into_iter();
    let explained = found.into_iter().map(|item| {
        let own: Vec<_> = reasons.by_ref().take(item.missing().len()).collect();
        let in_other_case = item.in_other_case(&own, &targets);
        (item, own, in_other_case)
    });
    let explained: Vec<_> = explained.collect();
    let corrected = explained.iter().filter_map(|(.., own)| own.as_deref());
    // If they cannot be used, they are not worth suggesting.
    let matched = matched(repo, corrected).unwrap_or_default();
    let matched: HashSet<_> = matched.into_iter().map(str::to_owned).collect();
    let findings = explained.into_iter().map(|(item, reasons, in_other_case)| {
        let in_other_case = in_other_case.filter(|own| matched.contains(own));
        item.into_finding(&reasons, in_other_case.as_deref())
    });
    findings.collect()
}

/// Something to report. Why a path leads nowhere is known only when all of them
/// have been found, because Git is asked only once.
enum Found<'r> {
    Finding(Finding),
    Link {
        file: FilePath,
        /// All the paths of the document that make it a managed one.
        documents: Rc<[&'r FilePath]>,
        line: usize,
        times: usize,
        /// As it was written.
        destination: String,
        missing: Missing,
        /// What to write instead, if it leads to a line of a file that exists.
        with_line: Option<String>,
    },
    Pattern {
        file: FilePath,
        pattern: Text,
        /// Paths that may say why it matches nothing. The first is what it says
        /// before any wildcard, if that is missing.
        missing: Vec<Missing>,
    },
}

/// The documents in which every link and citation must lead somewhere: records,
/// entry files and Markdown with a limit. Each has the paths that lead to it.
type Managed<'r> = HashMap<FilePath, Vec<&'r FilePath>>;

fn check_files<'r>(
    repo: &'r Repo,
    config: &Config,
    records: &Records,
    targets: &Targets,
) -> Vec<Found<'r>> {
    let mut managed: Managed<'r> = Managed::new();
    for path in repo.files() {
        let is_record = records.ids_in(path).is_some();
        let is_managed = is_record || path.is_markdown() && config.limit_for(path).is_some();
        if is_managed && let Ok(real) = repo.locate(path) {
            managed.entry(real).or_default().push(path);
        }
    }
    // They are in order.
    let listed = |path: &FilePath| {
        let position = repo.files().binary_search(path).ok()?;
        Some(&repo.files()[position])
    };
    let citations = Citations::new(records);
    let mut found = Vec::new();
    let mut not_searched = Vec::new();
    // Finding them takes long for one that starts a long chain.
    let mut replacements: HashMap<String, Vec<&Record>> = HashMap::new();
    // Files that Git does not list, although symlinks lead to them.
    let mut unlisted = HashSet::new();
    let paths: Vec<_> = if records.prefixes().is_empty() {
        let documents = managed.iter();
        let mut paths: Vec<_> = documents
            .map(|(real, paths)| listed(real).unwrap_or(paths[0]))
            .collect();
        paths.sort_unstable();
        paths
    } else {
        repo.files().iter().collect()
    };
    for path in paths {
        let (real, contents) = match repo.locate_and_read(path) {
            Ok(read) => read,
            Err(
                ReadError::Io(_)
                | ReadError::TooLarge {
                    is_binary: false, ..
                },
            ) => {
                not_searched.push(path);
                continue;
            }
            // There is no text here to search.
            Err(_) => continue,
        };
        if records.is_set_apart(path) {
            continue;
        }
        // Findings are about the path of the file itself, if Git lists it.
        let is_known = real != *path && (listed(&real).is_some() || !unlisted.insert(real.clone()));
        if is_known || tokens::is_binary(&contents) {
            continue;
        }
        let text = String::from_utf8_lossy(&contents);
        let documents = managed.get(&real);
        let mut in_file = Vec::new();
        if let Some(documents) = documents {
            in_file = broken_links(targets, path, documents, &text);
        }
        let is_entry = documents.is_some_and(|paths| paths.iter().any(entry::is_entry));
        for citation in citations.in_text(path, &text) {
            let finding = if !records.exists(&citation.id) {
                missing_record(path, &citation, documents.is_some())
            } else if is_entry || !path.is_markdown() {
                let newer = replacements
                    .entry(citation.id.clone())
                    .or_insert_with(|| records.successors(&citation.id).known);
                let Some(finding) = superseded(path, &citation, newer) else {
                    continue;
                };
                finding
            } else {
                continue;
            };
            in_file.push((citation.line, Found::Finding(finding)));
        }
        in_file.sort_by_key(|&(line, _)| line);
        found.extend(in_file.into_iter().map(|(_, item)| item));
    }
    // Any that has a limit has an error already.
    not_searched.retain(|path| {
        config.limit_for(path).is_none()
            && records.ids_in(path).is_none()
            && !records.ignores_ids_in(path)
    });
    found.extend(note_not_searched(&not_searched).map(Found::Finding));
    found
}

/// Finds the links in a document that lead nowhere, each once, with their lines.
/// If symlinks lead to it, it may have been written for any of their folders.
fn broken_links<'r>(
    targets: &Targets,
    file: &FilePath,
    documents: &[&'r FilePath],
    text: &str,
) -> Vec<(usize, Found<'r>)> {
    let shared: Rc<[_]> = documents.into();
    let mut known: HashMap<String, Option<usize>> = HashMap::new();
    let mut lines = Lines::new(text);
    let mut found: Vec<(usize, Found)> = Vec::new();
    for link in Markdown::parse(text).links {
        if let Some(index) = known.get(&link.destination) {
            if let Some((_, Found::Link { times, .. })) = index.map(|index| &mut found[index]) {
                *times += 1;
            }
            continue;
        }
        let mut missing = None;
        for document in std::iter::once(&file).chain(documents) {
            match targets.of_link(document, &link.destination) {
                Some(Target::Missing(own)) => missing = missing.or(Some(own)),
                _ => {
                    missing = None;
                    break;
                }
            }
        }
        known.insert(
            link.destination.clone(),
            missing.is_some().then_some(found.len()),
        );
        if let Some(missing) = missing {
            let line = lines.at(link.place);
            let leads_to_file = |path: &str| {
                let mut documents = std::iter::once(&file).chain(documents);
                documents.any(|own| matches!(targets.of_link(own, path), Some(Target::File(_))))
            };
            let with_line = links::with_line(&link.destination)
                .filter(|(path, _)| leads_to_file(path))
                .map(|(_, link)| link);
            let link = Found::Link {
                file: file.clone(),
                documents: Rc::clone(&shared),
                line,
                times: 1,
                destination: link.destination,
                missing,
                with_line,
            };
            found.push((line, link));
        }
    }
    found
}

fn missing_record(file: &FilePath, citation: &Citation, is_managed: bool) -> Finding {
    let id = excerpt(&citation.id);
    let line = citation.line;
    let message = format!(
        "{file}:{line}: this cites {id}{}, but no record has that ID.",
        and_more(citation.times)
    );
    let is_markdown = file.is_markdown();
    let (kind, next_step) = match (is_managed, is_markdown) {
        (true, _) => (
            Kind::CitationMissingInDocument,
            "Correct the ID, or put backticks around it if it is only an example.".to_owned(),
        ),
        (false, true) => (
            Kind::CitationMissingElsewhere,
            "Correct the ID, or put backticks around it if it does not mean a record.".to_owned(),
        ),
        (false, false) => (
            Kind::CitationMissingElsewhere,
            format!(
                "Correct the ID.{} If only this one does not, there is nothing to do.",
                how_to_ignore()
            ),
        ),
    };
    Finding::new(kind, message, next_step)
        .in_file(file.exact())
        .on_line(line)
        .about_record(&*citation.id)
}

/// Warns about a citation of a record that these replaced. Nothing without any: it
/// is not superseded, or what replaced it is not known and the record has an error.
fn superseded(file: &FilePath, citation: &Citation, newer: &[&Record]) -> Option<Finding> {
    if newer.is_empty() {
        return None;
    }
    let names = list_in_words(newer, |record| record.id.clone());
    let (id, line) = (excerpt(&citation.id), citation.line);
    let message = format!(
        "{file}:{line}: this cites {id}{}, which {names} {}.",
        and_more(citation.times),
        if newer.len() == 1 {
            "replaced"
        } else {
            "together replaced"
        },
    );
    let mut next_step = format!(
        "Check that this still agrees with {names}, and cite {} instead.",
        if newer.len() == 1 {
            "that"
        } else {
            "those that apply"
        },
    );
    if !file.is_markdown() {
        next_step.push_str(&how_to_ignore());
    }
    let finding = Finding::new(Kind::CitationSuperseded, message, next_step);
    Some(finding.in_file(file.exact()).on_line(line))
}

/// What to do about code whose IDs are only examples. Backticks only work in Markdown.
fn how_to_ignore() -> String {
    format!(
        " If no ID in this file means a record, as in a test with examples, add its path to \
         `{IGNORE_KEY}`, a list under `[records]` in {CONFIG_FILE}."
    )
}

/// Such as ` and 2 more times`, for something that was found this often.
fn and_more(times: usize) -> String {
    match times {
        0 | 1 => String::new(),
        _ => format!(" (and {} below)", count(times - 1, "more time")),
    }
}

fn note_not_searched(paths: &[&FilePath]) -> Option<Finding> {
    if paths.is_empty() {
        return None;
    }
    let (are, they) = if paths.len() == 1 {
        ("is", "it is")
    } else {
        ("are", "they are")
    };
    let message = format!(
        "{} {are} not searched for citations, because {they} over 10 MiB or cannot be read: {}.",
        count(paths.len(), "file"),
        list(paths, |path| path.to_string()),
    );
    let next_step = "There is nothing to do unless they should cite records.";
    Some(Finding::new(Kind::CitationsNotChecked, message, next_step))
}

/// Checks the patterns of every record that still applies. Those of retired ones
/// may be about code that is gone.
fn check_patterns<'r>(repo: &Repo, records: &Records, targets: &Targets) -> Vec<Found<'r>> {
    let mut found = Vec::new();
    let mut valid = Vec::new();
    let current = records.all().iter();
    for record in current.filter(|record| record.group != Group::Retired) {
        for pattern in &record.paths {
            let file = &record.file;
            match patterns::check(&pattern.text) {
                Ok(()) => valid.push((file, pattern)),
                Err(Mistake { problem, next_step }) => {
                    let kind = Kind::RecordInvalidField;
                    let finding = about_pattern(kind, file, pattern, problem, &next_step);
                    found.push((file, pattern.line, Found::Finding(finding)));
                }
            }
        }
    }
    let matched = match matched(repo, valid.iter().map(|(_, pattern)| &*pattern.text)) {
        Ok(matched) => matched,
        Err(problem) => {
            let message = format!("the patterns in `paths` cannot be used: {problem}.");
            let finding = Finding::new(Kind::RecordInvalidField, message, "Use shorter ones.");
            return vec![Found::Finding(finding)];
        }
    };
    for (file, pattern) in valid {
        let item = if matched.contains(&*pattern.text) {
            link_to_folder(targets, file, pattern)
        } else {
            Some(unmatched(targets, file, pattern))
        };
        found.extend(item.map(|item| (file, pattern.line, item)));
    }
    found.sort_by_key(|&(file, line, _)| (file, line));
    found.into_iter().map(|(_, _, item)| item).collect()
}

/// Finds which of these patterns match a file. They must have passed
/// `patterns::check`. Give them all at once, because this goes through every file.
pub fn matched<'p>(
    repo: &Repo,
    texts: impl Iterator<Item = &'p str>,
) -> Result<HashSet<&'p str>, String> {
    let texts: BTreeSet<&str> = texts.collect();
    let texts: Vec<_> = texts.into_iter().collect();
    let mut matched = HashSet::new();
    if texts.is_empty() {
        return Ok(matched);
    }
    let patterns = Patterns::new(texts.iter().copied())?;
    for path in repo.files().iter().chain(repo.left_out()) {
        let matches = patterns.matching(path).into_iter();
        matched.extend(matches.map(|(position, _)| texts[position]));
    }
    Ok(matched)
}

/// Describes what is wrong with a pattern. The texts need not be safe to print.
fn about_pattern(
    kind: Kind,
    file: &FilePath,
    pattern: &Text,
    problem: &str,
    next_step: &str,
) -> Finding {
    let line = pattern.line;
    let message = format!(
        "{file}:{line}: \"{}\" in `paths` {}",
        excerpt(&pattern.text),
        printable(problem)
    );
    Finding::new(kind, message, printable(next_step))
        .in_file(file.exact())
        .on_line(line)
}

/// Explains a pattern that matches only a symlink to a folder, which Git lists as
/// a file.
fn link_to_folder<'r>(targets: &Targets, file: &FilePath, pattern: &Text) -> Option<Found<'r>> {
    if patterns::is_glob(&pattern.text) {
        return None;
    }
    let Target::Folder(folder) = targets.at(&pattern.text, true) else {
        return None;
    };
    let problem = "is a symlink to a folder, and matches none of the files in it.";
    let next_step = format!("Write \"{}\" instead.", patterns::join(&folder, "**"));
    let kind = Kind::PatternMatchesNothing;
    let finding = about_pattern(kind, file, pattern, problem, &next_step);
    Some(Found::Finding(finding))
}

/// Explains a pattern that matches no file, or finds the paths that may do so.
fn unmatched<'r>(targets: &Targets, file: &FilePath, pattern: &Text) -> Found<'r> {
    let (start, rest) = patterns::split(&pattern.text);
    let mut missing = Vec::new();
    let (problem, next_step) = match targets.at(start, !rest.is_empty()) {
        Target::Folder(folder) if folder == start && rest.is_empty() => (
            "is a folder, and matches none of the files in it.",
            format!("Write \"{folder}/**\" for every file in it."),
        ),
        Target::Folder(path) | Target::File(path) if path != start => (
            "leads through a symlink, and matches only the paths that files have without one.",
            format!("Write \"{}\" instead.", corrected(targets, &path, rest)),
        ),
        Target::Nested => (
            "is in a submodule or another repository inside this one, whose files Loadline does \
             not see.",
            "Remove it, or keep the record in that repository.".to_owned(),
        ),
        Target::Outside => (
            "leads through a symlink out of the repository, where Loadline never reads.",
            "Remove it, or write the path of a file in the repository.".to_owned(),
        ),
        target => {
            if let Target::Missing(path) = target {
                missing.push(path);
            }
            if !rest.is_empty() {
                // Git can only say whether it ignores a path, not a pattern.
                let example = rest.replace("**", "*").replace('*', "x");
                missing.push(Missing::new(&patterns::join(start, &example)));
            }
            return Found::Pattern {
                file: file.clone(),
                pattern: pattern.clone(),
                missing,
            };
        }
    };
    let kind = Kind::PatternMatchesNothing;
    Found::Finding(about_pattern(kind, file, pattern, problem, &next_step))
}

/// The pattern to write for a path that exists and what followed it, which is
/// nothing for a pattern without a wildcard. A folder needs one for its files.
fn corrected(targets: &Targets, path: &str, rest: &str) -> String {
    match targets.at(path, true) {
        Target::Folder(folder) => {
            patterns::join(&folder, if rest.is_empty() { "**" } else { rest })
        }
        _ => patterns::join(path, rest),
    }
}

impl Found<'_> {
    fn missing(&self) -> &[Missing] {
        match self {
            Self::Finding(_) => &[],
            Self::Link { missing, .. } => std::slice::from_ref(missing),
            Self::Pattern { missing, .. } => missing,
        }
    }

    /// The pattern that this is about, in the letter case of what exists, if that
    /// differs. It may match nothing either.
    fn in_other_case(&self, reasons: &[Reason], targets: &Targets) -> Option<String> {
        let Self::Pattern { pattern, .. } = self else {
            return None;
        };
        let (_, rest) = patterns::split(&pattern.text);
        match reasons.first() {
            // For a pattern without a missing start, this is only about the example.
            Some(Reason::OtherCase(other)) if rest.is_empty() || reasons.len() > 1 => {
                let corrected = corrected(targets, other, rest);
                patterns::check(&corrected).is_ok().then_some(corrected)
            }
            _ => None,
        }
    }

    /// Words this, given the reason for each of `missing`, and the pattern to write
    /// if only the letter case is wrong.
    fn into_finding(self, reasons: &[Reason], in_other_case: Option<&str>) -> Finding {
        match self {
            Self::Finding(finding) => finding,
            Self::Link {
                file,
                documents,
                line,
                times,
                destination,
                missing,
                with_line,
            } => {
                let (reason, mut next_step) = explain_link(&missing.path(), &reasons[0]);
                if let Some(link) = with_line {
                    next_step = format!("Write {} to link to a line.", printable(&link));
                } else if let Reason::Absent {
                    same_name: Some(other),
                } = &reasons[0]
                    && !std::iter::once(&file)
                        .chain(documents.iter().copied())
                        .any(|own| own.exact() == **other)
                {
                    next_step = format!(
                        "Did you mean {}?",
                        links::relative(&file, other, &destination)
                    );
                }
                let message = format!(
                    "{file}:{line}: the link to {}{} is broken, because {reason}",
                    excerpt(&destination),
                    and_more(times)
                );
                Finding::new(Kind::LinkBroken, message, next_step)
                    .in_file(file.exact())
                    .on_line(line)
            }
            Self::Pattern { file, pattern, .. } => {
                let (problem, next_step) = explain_pattern(&pattern.text, reasons, in_other_case);
                let kind = Kind::PatternMatchesNothing;
                about_pattern(kind, &file, &pattern, problem, &next_step)
            }
        }
    }
}

/// Says why a link to this path is broken, and what to do. Both are safe to print.
fn explain_link(path: &str, reason: &Reason) -> (String, String) {
    if path.contains('\\') {
        return (
            "it has a backslash.".to_owned(),
            "Separate folders with forward slashes.".to_owned(),
        );
    }
    match reason {
        Reason::OtherCase(other) => (
            format!(
                "it differs in upper and lower case from {}, which matters on GitHub and Linux.",
                printable(other)
            ),
            "Write the path with the same letters.".to_owned(),
        ),
        Reason::Ignored => (
            format!(
                "Git ignores {}, so other people do not have it.",
                excerpt(path)
            ),
            "Link to a file that is in the repository, or put backticks around the path instead."
                .to_owned(),
        ),
        Reason::Absent { .. } => (
            format!("{} does not exist.", excerpt(path)),
            "Correct the path, or remove the link.".to_owned(),
        ),
    }
}

/// Says why a pattern matches nothing, and what to do. The second is not safe to
/// print.
fn explain_pattern(
    pattern: &str,
    reasons: &[Reason],
    in_other_case: Option<&str>,
) -> (&'static str, String) {
    let (_, rest) = patterns::split(pattern);
    if reasons.contains(&Reason::Ignored) {
        return (
            "matches no file, because Git ignores what it names.",
            "Write the path of files that are in the repository, or remove it.".to_owned(),
        );
    }
    if let Some(corrected) = in_other_case {
        return (
            "matches no file, because upper and lower case differ.",
            format!("Write \"{corrected}\" instead."),
        );
    }
    match reasons.first() {
        Some(Reason::Absent {
            same_name: Some(other),
        }) if rest.is_empty() => (
            "matches no file.",
            format!("Did you mean \"{other}\"? Otherwise, remove it."),
        ),
        _ => {
            let wildcards = if rest.is_empty() {
                ""
            } else {
                " `*` stays within one file or folder name, and `**` is any number of folders."
            };
            (
                "matches no file.",
                format!(
                    "Correct it, remove it, or change the status of the record if it no longer \
                     applies.{wildcards}"
                ),
            )
        }
    }
}
