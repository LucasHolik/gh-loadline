//! Decides whether a repository is ready for the `[records]` table, and says what to do
//! first if it is not. Records that are too long are no reason, because the baseline of
//! `init` has room for them.

use std::collections::HashSet;

use super::{View, sizes};
use crate::check::Report;
use crate::citations::{Citations, ids_in};
use crate::config::{BASELINE_FILE, Config, FILE as CONFIG_FILE};
use crate::findings::{Finding, Findings, Kind, Severity};
use crate::logs::{self, Foreign, Source};
use crate::records::Records;
use crate::repo::{FilePath, Repo};
use crate::text::{count, excerpt, list_at_most, thousands};
use crate::tokens;

/// The most logs that a step names.
const MOST_LOGS: usize = 5;
/// The most places with an ID that a step names.
const MOST_PLACES: usize = 20;

/// What documents cite, although no record has it.
#[derive(Default)]
pub struct Unknown {
    /// Each ID once for each document.
    cited: Vec<Cited>,
    /// Every document that has such an ID, even if only as an example. One may be a log.
    documents: Vec<FilePath>,
}

struct Cited {
    id: String,
    path: FilePath,
    /// The first line that has it, and how many times the document does.
    line: usize,
    times: usize,
}

/// Finds every ID that a Markdown file cites and no record has. `check` looks only for those
/// of a type that has a record, so it would pass until somebody wrote the first one (E-082).
pub fn unknown_ids(repo: &Repo, config: &Config, records: &Records) -> Unknown {
    let types = config.record_types().iter();
    let prefixes: HashSet<String> = types.map(|own| own.prefix.clone()).collect();
    let citations = Citations::with_prefixes(records, &prefixes);
    let mut unknown = Unknown::default();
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
        let text = String::from_utf8_lossy(&contents);
        if ids_in(&text, &prefixes).all(|(_, id)| records.exists(id)) {
            continue;
        }
        unknown.documents.push(path.clone());
        let cited = citations.in_text(path, &text).into_iter();
        let cited = cited.filter(|own| !records.exists(&own.id));
        unknown.cited.extend(cited.map(|own| Cited {
            id: own.id,
            path: path.clone(),
            line: own.line,
            times: own.times,
        }));
    }
    unknown
}

impl Unknown {
    pub fn is_empty(&self) -> bool {
        self.cited.is_empty()
    }

    /// The documents that `import` can turn into records.
    fn sources(&self, now: &View) -> Vec<Source> {
        if self.is_empty() {
            return Vec::new();
        }
        let read = |path| Source::read(&now.repo, &now.config, &now.records, path);
        self.documents.iter().filter_map(read).collect()
    }
}

/// The errors, other than those about length that a new baseline settles, that `check`
/// would have with the table.
pub fn count_errors(with_table: &View, before: &Report, has_baseline: bool) -> usize {
    let new = with_table.report.since(before, None);
    let errors = with_table.report.findings().filter(is_error);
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

/// Whether this is an error of its own. One about a citation is in `Unknown` too.
fn is_error(own: &&Finding) -> bool {
    own.severity() == Severity::Error && own.kind() != Kind::CitationMissingInDocument
}

/// Completes "because", given that at least one of these is not empty.
pub fn explain(unknown: &Unknown, errors: usize) -> String {
    let mut reasons = Vec::new();
    if let Some(first) = unknown.cited.first() {
        let ids: HashSet<_> = unknown.cited.iter().map(|own| &own.id).collect();
        let more = match ids.len() {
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
///
/// What is left after a log has become records depends on them. So there, the steps end
/// with another run of `init`, to which `import` leads too.
pub fn steps(now: &View, unknown: &Unknown) -> Result<Vec<String>, String> {
    let mut steps = Vec::new();
    let sources = unknown.sources(now);
    let cited = unknown.cited.iter().map(|own| own.id.as_str()).collect();
    let logs = Source::choose(&sources, &cited);
    let is_in_logs = |own: &&Cited| logs.iter().any(|log| log.entries.contains_key(&own.id));
    let left = unknown.cited.iter();
    let left: Vec<_> = left.filter(|own| !is_in_logs(own)).collect();
    if !left.is_empty() {
        let named = list_at_most(MOST_PLACES, &left, |own| {
            let more = match own.times {
                1 => String::new(),
                times => format!(" and {} below", count(times - 1, "more time")),
            };
            format!("{} ({}:{}{more})", excerpt(&own.id), own.path, own.line)
        });
        steps.push(format!(
            "Correct these IDs, which no record has{}, or put backticks around those that mean no \
             record: {named}.{}",
            if logs.is_empty() {
                ""
            } else {
                " and no entry of the logs below"
            },
            if may_outgrow_baseline(now, &left)? {
                format!(
                    " A file in {BASELINE_FILE} may not grow, not even by backticks, so shorten \
                     something else in it."
                )
            } else {
                String::new()
            }
        ));
    }
    if !logs.is_empty() {
        steps.push(explain_logs(&logs));
        return Ok(steps);
    }

    let config = now.load_config()?.with_records_checked();
    let later = View::with_config(now.repo.clone(), config);
    let mut errors = Findings::default();
    // Without the table, a conflict in the frontmatter of a record has an error of another
    // kind, which an earlier step names.
    let place = |own: &Finding| (own.path().map(str::to_owned), own.line());
    let known = now.report.findings();
    let known = known.filter(|own| own.kind() == Kind::MergeConflict);
    let known: HashSet<_> = known.map(place).collect();
    let is_known =
        |own: &Finding| own.kind() == Kind::RecordInvalidFrontmatter && known.contains(&place(own));
    let new = later.report.since(&now.report, None).into_iter();
    let new = new.filter(|own| is_error(own) && !is_known(own));
    new.for_each(|own| errors.add(own.clone()));
    let errors = errors.to_string();
    if !errors.is_empty() {
        steps.push(format!(
            "Correct this, on which `loadline check` fails once it looks at records:\n\n     {}\n",
            errors.trim_end().replace('\n', "\n     ")
        ));
    }
    steps.push(if left.len() > MOST_PLACES {
        "Run `loadline init` again, and do what it says. It names the rest of these IDs.".to_owned()
    } else {
        format!(
            "Add this line at the end of {CONFIG_FILE}. Then `loadline check` looks at every \
             decision, bug and edge case, and at citations and links:\n\n     [records]\n"
        )
    });
    Ok(steps)
}

/// Whether a file that may not grow has one of these, or may load one that does.
fn may_outgrow_baseline(now: &View, cited: &[&Cited]) -> Result<bool, String> {
    let sizes = sizes(&now.repo)?;
    let mut bound = sizes.iter().filter(|own| own.baseline.is_some());
    Ok(bound.any(|own| own.imports > 0 || cited.iter().any(|cited| cited.path == own.path)))
}

fn explain_logs(logs: &[&Source]) -> String {
    let (start, then) = match logs.len() {
        1 => (
            "Turn this log into records, because documents cite the IDs of its entries. The command \
             shows what would become of it",
            "Then run it with `--write`, and do what that says. It leads to `loadline init` again, \
             which names",
        ),
        _ => (
            "Turn these logs into records, because documents cite the IDs of their entries. Each \
             command shows what would become of one",
            "Then run the first one with `--write`, and do what that says. It leads to `loadline \
             init` again, which names the next log, or",
        ),
    };
    let mut text = format!("{start}, and writes nothing without `--write`:\n");
    for own in logs.iter().take(MOST_LOGS) {
        let entries = name_entries(own.entries.len());
        text.push_str(&format!(
            "\n     {} ({entries})",
            logs::import_command(&own.path)
        ));
    }
    if logs.len() > MOST_LOGS {
        text.push_str(&format!("\n     and {} more", logs.len() - MOST_LOGS));
    }
    text.push_str(&format!(
        "\n\n   {then} what else comes before `loadline check` can look at records.\n"
    ));
    text
}

/// How to import logs whose IDs no type has. That is not needed for `check` to pass, and
/// comes after the steps, because each may depend on those before it.
pub fn explain_foreign(foreign: &Foreign, has_table: bool) -> String {
    let named = list_at_most(MOST_LOGS, &foreign.logs, |(path, entries, first)| {
        format!("{path} ({}, such as {first})", name_entries(*entries))
    });
    let (these, them, each) = match foreign.logs.len() {
        1 => ("This log has", "it", "it"),
        _ => ("These logs have", "them", "each"),
    };
    let start = format!("{these} IDs that no type of record has: {named}. To turn {them} into");
    if !has_table {
        return format!(
            "{start} records too, run `loadline init` again after these steps. It then has the \
             lines for {CONFIG_FILE}."
        );
    }
    let commands = foreign.logs.iter().take(MOST_LOGS);
    let commands = commands.map(|(path, ..)| format!("     {}", logs::import_command(path)));
    let mut commands = commands.collect::<Vec<_>>().join("\n");
    if foreign.logs.len() > MOST_LOGS {
        commands.push_str("\n     and so on");
    }
    let lines = foreign.lines.trim_end().replace('\n', "\n     ");
    let lines = lines.replace("\n     \n", "\n\n");
    format!(
        "{start} records too, add these lines at the end of {CONFIG_FILE}:\n\n     {lines}\n\n\
         Then look at what would become of {each}, which writes nothing without `--write`:\n\n\
         {commands}"
    )
}

fn name_entries(number: usize) -> String {
    match number {
        1 => "1 entry".to_owned(),
        _ => format!("{} entries", thousands(number)),
    }
}
