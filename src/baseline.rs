//! Compares the baseline with the files as they are now, for `check`, and holds the
//! `baseline` command, which lowers it.

mod renamed;

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use crate::check;
use crate::config::{BASELINE_FILE, BaselineEntry, Config, DEFAULT_RECORD_LIMIT, Limit};
use crate::entry;
use crate::findings::{Finding, Kind};
use crate::imports::{Absent, Imports};
use crate::measure::{self, Measured};
use crate::records::Records;
use crate::repo::{FilePath, ReadError, Repo};
use crate::text::{count, list_in_words, thousands};
use crate::writing::{self, Written};
use renamed::{Gone, New};

/// The most entries that a list of the command names.
const MOST_LISTED: usize = 30;
const MOST_NOTES: usize = 10;

/// Every entry of the baseline, with what became of its file.
pub struct Review<'c> {
    entries: Vec<(&'c BaselineEntry, State)>,
}

/// What became of the file of an entry. The reasons are safe to print.
enum State {
    /// It is over its limit.
    Over {
        file: Measured,
        /// Whether `check` measures it, and not only once records are checked.
        is_checked: bool,
    },
    /// It may be any size that it has now. The reason continues a sentence that
    /// starts with its path.
    NotNeeded { reason: String, is_checked: bool },
    /// Another file may be the same one with a new name. No two entries have the same.
    Gone(Option<NewName>),
    /// Nobody can tell now. The reason starts with "it".
    Unknown(String),
}

/// The file that one that is gone probably is now.
struct NewName {
    path: FilePath,
    /// How many tokens it has more than the entry allows.
    grown_by: usize,
}

impl NewName {
    /// What is left to do once the entry has the new path, to go on with a sentence.
    fn explain_growth(&self) -> String {
        if self.grown_by == 0 {
            return String::new();
        }
        let tokens = count(self.grown_by, "token");
        format!(" Because it has grown since, it also has to lose {tokens}.")
    }
}

/// Compares every entry with its file. `measured` has the files with a limit whose
/// sizes are known. Nothing if there is no baseline.
pub fn review<'c>(
    repo: &Repo,
    config: &'c Config,
    records: &Records,
    imports: &mut Imports,
    measured: &[Measured],
) -> Option<Review<'c>> {
    let baseline = config.baseline()?;
    let mut entries = Vec::new();
    let left_out: HashSet<&FilePath> = repo.left_out().iter().collect();
    // One may have two paths, through a symlink, so only the name counts.
    let names_left_out = left_out.iter().filter_map(|own| own.as_ref().file_name());
    let names_left_out: HashSet<&OsStr> = names_left_out.collect();
    // Imports that are not there, each with the position of the entry.
    let mut missing: Vec<(usize, PathBuf)> = Vec::new();
    for (index, entry) in baseline.entries().iter().enumerate() {
        let mut state = if left_out.contains(&entry.path) {
            State::Unknown("it was left out by a sparse checkout".to_owned())
        } else {
            examine(repo, config, records, imports, entry)
        };
        // A smaller size may only mean that something it loads is not here.
        let is_smaller = match state {
            State::Over { ref file, .. } => file.tokens < entry.tokens,
            State::NotNeeded { .. } => true,
            State::Gone(_) | State::Unknown(_) => false,
        };
        if is_smaller
            && entry::loads_imports(&entry.path)
            && let Ok(real) = repo.locate(&entry.path)
        {
            for absent in imports.absent(&real) {
                let is_left_out = |path: &Path| {
                    let name = path.file_name();
                    name.is_some_and(|name| names_left_out.contains(name))
                };
                let reason = match absent {
                    Absent::Unreadable => "it imports a file that cannot be read".to_owned(),
                    Absent::InNested(folder) => format!(
                        "it imports a file in {}, another Git repository, that is not here",
                        FilePath::from_the_top(&folder)
                    ),
                    Absent::Missing(path) | Absent::Mentioned(path) if is_left_out(&path) => {
                        "it imports a file that a sparse checkout left out".to_owned()
                    }
                    Absent::Missing(path) => {
                        missing.push((index, path));
                        continue;
                    }
                    Absent::Mentioned(_) => continue,
                };
                state = State::Unknown(reason);
            }
        }
        entries.push((entry, state));
    }
    let paths: Vec<&Path> = missing.iter().map(|(_, path)| path.as_path()).collect();
    for ((index, _), is_ignored) in missing.iter().zip(repo.are_ignored(&paths)) {
        if is_ignored {
            let reason = "it imports a file that Git ignores and that is not here, but may be on \
                          other machines";
            entries[*index].1 = State::Unknown(reason.to_owned());
        }
    }

    find_new_names(config, records, measured, &mut entries);
    Some(Review { entries })
}

/// Finds the file that each one that is gone may be now, among those that are over their
/// limits without an entry.
fn find_new_names(
    config: &Config,
    records: &Records,
    measured: &[Measured],
    entries: &mut [(&BaselineEntry, State)],
) {
    let mut gone = Vec::new();
    let mut states = Vec::new();
    for (BaselineEntry { path, tokens, .. }, state) in entries {
        if let State::Gone(new) = state {
            let tokens = *tokens;
            gone.push(Gone { path, tokens });
            states.push(new);
        }
    }
    if gone.is_empty() {
        return;
    }
    let has_entry = |path: &FilePath| {
        config
            .baseline()
            .is_some_and(|own| own.tokens_for(path).is_some())
    };
    let new = |path: &FilePath, tokens, limit| New {
        path: path.clone(),
        tokens,
        limit,
    };
    let over = measured.iter().filter(|own| own.is_over());
    let over = over.map(|own| new(&own.path, own.tokens, own.limit));
    let mut without_entry: Vec<_> = over.filter(|own| !has_entry(&own.path)).collect();
    if config.record_limit().is_none() {
        let records = records.all().iter().filter_map(|own| {
            let tokens = records.tokens(&own.file)?;
            let has_none =
                !has_entry(&own.file) && measure::limit_for(config, records, &own.file).is_none();
            (tokens > DEFAULT_RECORD_LIMIT && has_none)
                .then(|| new(&own.file, tokens, DEFAULT_RECORD_LIMIT))
        });
        without_entry.extend(records);
    }
    let found = renamed::find(config, records, &gone, &without_entry);
    for ((state, old), now) in states.into_iter().zip(&gone).zip(found) {
        *state = now.map(|now| {
            let now = &without_entry[now];
            NewName {
                path: now.path.clone(),
                grown_by: measure::counted(records, &now.path, now.tokens)
                    .saturating_sub(old.tokens),
            }
        });
    }
}

/// Finds out what became of the file of one entry, taking imports that are not there
/// for nothing.
fn examine(
    repo: &Repo,
    config: &Config,
    records: &Records,
    imports: &mut Imports,
    entry: &BaselineEntry,
) -> State {
    let path = &entry.path;
    if repo.files().binary_search(path).is_err() {
        // This holds whether or not that one is checked out.
        if let Some(nested) = repo.nested_around(path) {
            return State::NotNeeded {
                reason: format!(
                    "is in {}, another Git repository, whose files Loadline does not check",
                    FilePath::from_the_top(nested)
                ),
                is_checked: true,
            };
        }
        return match repo.locate(path) {
            // Git may have failed to list it.
            Ok(_) if !repo.git_warnings().is_empty() => {
                State::Unknown("it is not in Git's list of files, and Git gave a warning".into())
            }
            Ok(_) => State::NotNeeded {
                reason: "is not a file that Loadline checks, because Git does not list it"
                    .to_owned(),
                is_checked: true,
            },
            Err(error @ ReadError::Io(_)) => State::Unknown(cannot_be_read(&error)),
            Err(_) => State::Gone(None),
        };
    }
    let limit = measure::limit_for(config, records, path);
    let is_checked = limit.is_some();
    // The baseline covers records before anyone has their length checked.
    let later = Limit {
        tokens: DEFAULT_RECORD_LIMIT,
        is_exact: true,
    };
    let limit = limit.or_else(|| records.is_measured(path).then_some(later));
    let Some(limit) = limit else {
        if records.unreadable().iter().any(|own| own.file == *path) {
            return State::Unknown("it cannot be read as a record".to_owned());
        }
        return match repo.read(path) {
            Err(ReadError::Missing | ReadError::Folder) => State::Gone(None),
            Err(error) => State::Unknown(cannot_be_read(&error)),
            Ok(_) => State::NotNeeded {
                reason: "has no limit".to_owned(),
                is_checked: true,
            },
        };
    };
    let load = match measure::load(repo, records, imports, path, &limit) {
        Ok(Some(load)) => load,
        Ok(None) => {
            return State::NotNeeded {
                reason: "is a binary file, which its limit is not for".to_owned(),
                is_checked,
            };
        }
        Err(ReadError::Missing | ReadError::Folder) => return State::Gone(None),
        Err(error) => return State::Unknown(cannot_be_read(&error)),
    };
    if !load.too_large.is_empty() {
        let names = list_in_words(&load.too_large, FilePath::to_string);
        return State::Unknown(format!("it loads {names}, too large to read"));
    }
    let file = Measured::new(config, records, path.clone(), limit.tokens, &load);
    if file.baseline.is_some() {
        return State::Over { file, is_checked };
    }
    let tokens = file.tokens;
    let limit = thousands(limit.tokens);
    let reason = if tokens > entry.tokens {
        format!("has a limit of {limit} tokens now, which is no less than its entry")
    } else {
        format!(
            "is within its limit, at {} of {limit} tokens",
            thousands(tokens)
        )
    };
    State::NotNeeded { reason, is_checked }
}

fn cannot_be_read(error: &ReadError) -> String {
    error.explain().0
}

impl Review<'_> {
    /// Entries to remove, as `check` reports them. It says nothing about records
    /// that are not checked, except that one is gone.
    pub fn findings(&self) -> Vec<Finding> {
        let findings = self.entries.iter().filter_map(|(entry, state)| {
            let BaselineEntry { path, line, .. } = entry;
            let place = format!("{BASELINE_FILE}:{line}");
            let remove = "Run `loadline baseline`, which removes the entry.";
            let finding = match state {
                State::NotNeeded {
                    reason,
                    is_checked: true,
                } => {
                    let message = format!("{place}: {path} {reason}, so it needs no entry.");
                    Finding::new(Kind::BaselineNotNeeded, message, remove)
                }
                State::Gone(new) => {
                    let message = format!("{place}: {path} is gone, but still has an entry.");
                    let next_step = match new {
                        Some(new) => format!(
                            "If {} is the same file with another name, change the path in this \
                             line to that, and keep the number.{} Otherwise, run `loadline \
                             baseline`, which removes the entry.",
                            new.path,
                            new.explain_growth()
                        ),
                        None => remove.to_owned(),
                    };
                    Finding::new(Kind::BaselineFileGone, message, next_step)
                }
                _ => return None,
            };
            Some(finding.in_file(BASELINE_FILE).on_line(*line))
        });
        findings.collect()
    }

    /// For the error about a file that probably had another name when its entry was
    /// written: what to do before it is shortened, by its path.
    pub fn renamed(&self) -> HashMap<&FilePath, String> {
        let renamed = self.entries.iter().filter_map(|(entry, state)| {
            let State::Gone(Some(new)) = state else {
                return None;
            };
            let advice = format!(
                "If {} is {} with another name, first change the path on line {} of \
                 {BASELINE_FILE}, as the warning about that line says.",
                new.path, entry.path, entry.line
            );
            Some((&new.path, advice))
        });
        renamed.collect()
    }

    /// How many files that `check` measures are smaller than their entries, but still
    /// need them.
    pub fn count_lowerable(&self) -> usize {
        let states = self.entries.iter();
        let is_lowerable = |(entry, state): &&(&BaselineEntry, State)| match state {
            State::Over {
                file,
                is_checked: true,
            } => file.tokens < entry.tokens,
            _ => false,
        };
        states.filter(is_lowerable).count()
    }
}

/// Lowers every entry of the baseline whose file is smaller now, and removes those
/// that are no longer needed. It never raises or adds one. The error is safe to
/// print, and then nothing was changed.
pub fn lower(repo: &Repo, config: &Config, records: &Records) -> Result<Written, String> {
    let nothing = |output| Written {
        output,
        notes: Vec::new(),
        is_changed: false,
    };
    let before = check::run(repo, config, records, false);
    let mut imports = Imports::new(repo);
    let review = review(repo, config, records, &mut imports, before.files());
    let (Some(baseline), Some(review)) = (config.baseline(), review) else {
        return Ok(nothing(format!(
            "There is no {BASELINE_FILE} at the top of this repository, so there is nothing to \
             lower. None was created."
        )));
    };

    let mut lowered = Vec::new();
    let mut removed = Vec::new();
    let mut unknown = Vec::new();
    let mut larger = Vec::new();
    let mut renamed = Vec::new();
    let mut sizes = Vec::new();
    for (entry, state) in &review.entries {
        let (path, old) = (&entry.path, count(entry.tokens, "token"));
        let mut remove = |reason: &str| {
            let comment = baseline.comment_of(entry);
            let comment = comment.map(|own| format!(". Its comment went too: {own}"));
            let comment = comment.unwrap_or_default();
            removed.push(format!(
                "- {path}: {old} removed, because it {reason}{comment}"
            ));
            None
        };
        sizes.push(match state {
            State::Over { file, .. } if file.tokens < entry.tokens => {
                let new = count(file.tokens, "token");
                lowered.push(format!("- {path}: {} to {new}", thousands(entry.tokens)));
                Some(file.tokens)
            }
            State::Over { file, .. } => {
                larger.extend(file.has_grown().then_some(path));
                Some(entry.tokens)
            }
            State::NotNeeded { reason, .. } => remove(reason),
            State::Gone(new) => {
                renamed.extend(new.as_ref().map(|new| {
                    format!(
                        "note: {path} is gone, and {} is over its limit without an entry. If \
                         it is the same file with another name, add a line for it to \
                         {BASELINE_FILE} with the old number, {}.{}",
                        new.path,
                        entry.tokens,
                        new.explain_growth()
                    )
                }));
                remove("is gone")
            }
            State::Unknown(reason) => {
                unknown.push(format!(
                    "note: {path} keeps its entry of {old}, because its size is not known now: \
                     {reason}."
                ));
                Some(entry.tokens)
            }
        });
    }

    let mut notes = shorten(unknown, MOST_NOTES, |more| {
        format!("note: {more} more keep their entries for reasons like these.")
    });
    notes.extend(shorten(renamed, MOST_NOTES, |more| {
        format!("note: {more} more are gone in the same way.")
    }));
    if !larger.is_empty() {
        let (is, its) = match larger.len() {
            1 => ("is", "its entry"),
            _ => ("are", "their entries"),
        };
        notes.push(format!(
            "note: {} {is} larger than {its}, which this command never raises. `loadline check` \
             says what to do.",
            list_in_words(&larger, |path| path.to_string())
        ));
    }
    let entries = |number| match number {
        1 => "1 entry".to_owned(),
        _ => format!("{} entries", thousands(number)),
    };
    let left = baseline.entries().len() - removed.len();
    if lowered.is_empty() && removed.is_empty() {
        let output = format!(
            "Nothing to lower or remove in {BASELINE_FILE}, which has {}. Nothing was changed.",
            entries(left)
        );
        return Ok(Written {
            notes,
            ..nothing(output)
        });
    }

    baseline.lower(repo, &sizes)?;
    let mut output = format!(
        "Lowered {} of {BASELINE_FILE} and removed {}. It has {} now.",
        entries(lowered.len()),
        thousands(removed.len()),
        entries(left)
    );
    for lines in [lowered, removed] {
        for line in shorten(lines, MOST_LISTED, |more| format!("- and {more} more")) {
            output.push('\n');
            output.push_str(&line);
        }
    }
    notes.extend(writing::explain_after(&before, BASELINE_FILE));
    Ok(Written {
        output,
        notes,
        is_changed: true,
    })
}

/// Keeps the first few of these, with a line that says how many more there are.
fn shorten(mut lines: Vec<String>, most: usize, explain: impl Fn(&str) -> String) -> Vec<String> {
    let more = lines.len().saturating_sub(most);
    if more > 0 {
        lines.truncate(most);
        lines.push(explain(&thousands(more)));
    }
    lines
}
