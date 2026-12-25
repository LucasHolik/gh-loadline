//! Decides whether a repository is ready for the `[records]` table, and says what to do
//! first if it is not. Records that are too long are no reason, because the baseline of
//! `init` has room for them.

use std::collections::HashSet;

use super::View;
use crate::check::Report;
use crate::citations::Citations;
use crate::config::{Config, FILE as CONFIG_FILE};
use crate::findings::{Finding, Findings, Kind, Severity};
use crate::logs;
use crate::records::Records;
use crate::repo::{FilePath, Repo};
use crate::text::{count, excerpt, list_at_most, thousands};
use crate::tokens;

/// The most IDs and logs that a step names.
const MOST_NAMED: usize = 5;

/// An ID that no record has, with the first place in a document that cites it.
pub struct Unknown {
    id: String,
    path: FilePath,
    line: usize,
}

/// Every ID that a Markdown file cites and no record has. `check` looks only for those of a
/// type that has a record, so it would pass until somebody wrote the first one (E-082).
pub fn unknown_ids(repo: &Repo, config: &Config, records: &Records) -> Vec<Unknown> {
    let types = config.record_types().iter();
    let prefixes: HashSet<String> = types.map(|own| own.prefix.clone()).collect();
    let citations = Citations::with_prefixes(records, &prefixes);
    let mut known = HashSet::new();
    let mut found = Vec::new();
    let documents = repo.files().iter().filter(|own| own.is_markdown());
    for path in documents.filter(|own| !records.is_set_apart(own)) {
        let Ok((real, contents)) = repo.locate_and_read(path) else {
            continue;
        };
        // One text with two names is searched once.
        if real != *path && repo.files().binary_search(&real).is_ok()
            || tokens::is_binary(&contents)
        {
            continue;
        }
        for own in citations.in_text(path, &String::from_utf8_lossy(&contents)) {
            if !records.exists(&own.id) && known.insert(own.id.clone()) {
                found.push(Unknown {
                    id: own.id,
                    path: path.clone(),
                    line: own.line,
                });
            }
        }
    }
    found
}

/// The errors, other than those about length that a new baseline settles, that `check`
/// would have with the table.
pub fn count_errors(with_table: &View, before: &Report, has_baseline: bool) -> usize {
    let new = with_table.report.since(before, None);
    let errors = with_table.report.findings();
    let errors = errors.filter(|own| own.severity() == Severity::Error);
    let is_settled = |own: &&Finding| match own.kind() {
        Kind::FileOverLimit if !has_baseline => true,
        // The table is not to blame.
        Kind::FileOverLimit | Kind::FileOverBaseline => {
            !new.iter().any(|new| std::ptr::eq(*new, *own))
        }
        _ => false,
    };
    errors.filter(|own| !is_settled(own)).count()
}

/// Completes "because", given that at least one of these is not empty.
pub fn explain(unknown: &[Unknown], errors: usize) -> String {
    let mut reasons = Vec::new();
    if let Some(first) = unknown.first() {
        let more = match unknown.len() {
            1 => String::new(),
            number => format!(" and {}", count(number - 1, "more ID")),
        };
        reasons.push(format!(
            "documents cite {}{more} that no record has",
            excerpt(&first.id)
        ));
    }
    if errors > 0 {
        let errors = count(errors, "problem");
        reasons.push(format!("`loadline check` would find {errors} with it"));
    }
    reasons.join(", and ")
}

/// What to do so that `check` passes with the table, in this order, which ends with adding
/// it. `now` is the repository without it, and has every other change.
pub fn steps(now: &View, unknown: &[Unknown]) -> Result<Vec<String>, String> {
    let config = now.load_config()?.with_records_checked();
    let later = View::with_config(now.repo.clone(), config);
    let mut steps = Vec::new();

    let mut in_logs: HashSet<String> = HashSet::new();
    let mut logs = Vec::new();
    let mut tried = HashSet::new();
    for path in unknown.iter().map(|own| &own.path) {
        if tried.insert(path) {
            let ids = logs::ids_in(&now.repo, &now.config, &now.records, path);
            if !ids.is_empty() {
                logs.push((path, ids.len()));
                in_logs.extend(ids);
            }
        }
    }
    if !logs.is_empty() {
        let mut text = "Turn these logs into records first, because documents cite the IDs of \
                        their entries. Each command shows what would become of one, and writes \
                        nothing without `--write`:\n"
            .to_owned();
        for (path, entries) in logs.iter().take(MOST_NAMED) {
            let entries = match entries {
                1 => "1 entry".to_owned(),
                _ => format!("{} entries", thousands(*entries)),
            };
            text.push_str(&format!("\n     {} ({entries})", import_command(path)));
        }
        if logs.len() > MOST_NAMED {
            text.push_str(&format!("\n     and {} more", logs.len() - MOST_NAMED));
        }
        steps.push(text + "\n");
    }

    let left = unknown.iter().filter(|own| !in_logs.contains(&own.id));
    let left: Vec<_> = left.collect();
    if !left.is_empty() {
        let named = list_at_most(MOST_NAMED, &left, |own| {
            format!("{} ({}:{})", excerpt(&own.id), own.path, own.line)
        });
        steps.push(format!(
            "Correct these IDs, which no record has{}, or put backticks around those that mean no \
             record: {named}.",
            if logs.is_empty() {
                ""
            } else {
                " and no entry of these logs"
            }
        ));
    }

    let mut errors = Findings::default();
    let new = later.report.since(&now.report, None).into_iter();
    let new = new.filter(|own| own.severity() == Severity::Error);
    new.for_each(|own| errors.add(own.clone()));
    let errors = errors.to_string();
    if !errors.is_empty() {
        steps.push(format!(
            "Correct this, on which `loadline check` fails once it looks at records:\n\n     {}\n",
            errors.trim_end().replace('\n', "\n     ")
        ));
    }
    steps.push(format!(
        "Add this line at the end of {CONFIG_FILE}. Then `loadline check` looks at every decision, \
         bug and edge case, and at citations and links:\n\n     [records]\n"
    ));
    Ok(steps)
}

/// The command for a log, which people paste into a shell.
fn import_command(path: &FilePath) -> String {
    let path = path.to_string();
    let is_plain = |letter: char| letter.is_alphanumeric() || "-_./".contains(letter);
    if path.chars().all(is_plain) && !path.starts_with('-') {
        format!("loadline import {path}")
    } else if !path.contains(['"', '$', '`', '\\', '!', '%']) && !path.starts_with('-') {
        format!("loadline import \"{path}\"")
    } else {
        format!("loadline import, with the path of {path}")
    }
}
