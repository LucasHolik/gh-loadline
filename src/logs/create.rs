//! Writes the records that a log would become, and says what to do next.

use std::cell::RefCell;
use std::cmp::Reverse;
use std::collections::{BTreeSet, HashSet};
use std::fmt::Write;
use std::path::Path;
use std::ptr;

use super::preview::{MOST_NAMED, entries};
use super::split::Split;
use super::{Draft, Log, documents, import_command};
use crate::check::{self, Report};
use crate::citations::ids_in;
use crate::config::{BASELINE_FILE, Config};
use crate::entry;
use crate::findings::{Finding, Findings, Kind, Severity};
use crate::measure::Measured;
use crate::records::{Records, SUPERSEDED};
use crate::repo::{Change, FilePath, Repo};
use crate::text::{count, excerpt, how_to_find, list_and_more, thousands};
use crate::writing::{self, Outcome, Target, Written};

/// The most things to settle that the error names. The preview has all of them.
const MOST_BLOCKERS: usize = 20;
/// The most other logs that are named. An import of one names the rest.
const MOST_LOGS: usize = 20;
/// The most records that may have replaced another one that are named.
const MOST_SUCCESSORS: usize = 3;

impl Log {
    /// Writes every record, or none if something has to be settled first. The error is
    /// safe to print.
    pub fn write(
        &self,
        repo: &Repo,
        config: &Config,
        records: &Records,
    ) -> Result<Written, String> {
        let blockers = self.blockers();
        if !blockers.is_empty() {
            return Err(self.explain_refusal(&blockers));
        }
        if self.drafts.is_empty() {
            let text = match self.imported.len() {
                1 => format!("The only entry of {} is a record", self.path),
                number => format!("All {} of {} are records", entries(number), self.path),
            };
            return Ok(Written {
                output: format!("{text} already, with the same text. There was nothing to write."),
                notes: Vec::new(),
                is_changed: false,
            });
        }

        let long: Vec<_> = self.drafts.iter().filter(|own| own.is_over()).collect();
        let baseline_path = FilePath::from_the_top(Path::new(BASELINE_FILE));
        let new_entries: Vec<_> = match config.baseline() {
            Some(baseline) => {
                let long = long.iter().map(|own| (&own.path, own.tokens));
                long.filter(|(path, _)| baseline.tokens_for(path).is_none())
                    .collect()
            }
            None => Vec::new(),
        };
        let baseline = match config.baseline() {
            Some(baseline) if !new_entries.is_empty() => {
                let new = baseline.with(&new_entries);
                let new = new.map_err(|error| format!("{error} Nothing was changed."))?;
                Some((baseline.text(), new))
            }
            _ => None,
        };
        let baseline = baseline.as_ref().map(|(old, new)| Change::Replace {
            path: &baseline_path,
            old: old.as_bytes(),
            new: new.as_bytes(),
        });
        let mut others: Vec<_> = self
            .drafts
            .iter()
            .map(|own| Change::Create {
                path: &own.path,
                new: own.contents.as_bytes(),
            })
            .collect();
        // The baseline changes before any long record is there. If something kills Loadline
        // half way, the next run finds the records that exist and adds no entries for them.
        // A short one comes first, if there is one. Of two runs at the same moment, only one
        // can create it, so the other fails before it changes the baseline, and does not undo
        // what the first one did to that.
        let short = self.drafts.iter().position(|own| !own.is_over());
        let short = short.map(|own| others.remove(own));
        let changes: Vec<_> = short.into_iter().chain(baseline).chain(others).collect();

        let targets: Vec<_> = self
            .drafts
            .iter()
            .map(|own| Target {
                id: &own.entry.id,
                path: &own.path,
                old_path: None,
            })
            .collect();
        // What to do next explains these.
        let superseded = self.drafts.iter().filter(|own| own.lacks_successor);
        let superseded: HashSet<_> = superseded.map(|own| own.path.exact()).collect();
        let is_long_known = !self.has_baseline;
        let long_paths: HashSet<_> = long.iter().map(|own| own.path.exact()).collect();
        let others = if self.has_table {
            self.other_logs(repo, records)
        } else {
            Vec::new()
        };
        // The IDs that `check` misses, but that entries of these logs have.
        let missing = RefCell::new(HashSet::new());
        let is_known = |finding: &Finding| {
            if let Some(id) = finding.record()
                && others.iter().any(|(_, ids)| ids.contains(id))
            {
                missing.borrow_mut().insert(id.to_owned());
                return true;
            }
            let paths = match finding.kind() {
                Kind::RecordSupersededByNone => &superseded,
                Kind::FileOverLimit if is_long_known => &long_paths,
                _ => return false,
            };
            finding.path().is_some_and(|own| paths.contains(own))
        };
        let before = check::run(repo, config, records, false);
        let Outcome { notes, after } = writing::write(repo, &before, &targets, &changes, is_known)?;
        let are_others_long = before.files().iter().any(Measured::is_over);
        // Until there is a `[records]` table, only `init` can say what comes before it, such as
        // another log, so nothing here names the table. A baseline that somebody wrote by hand
        // would keep `init` from accepting the other files that are too long already, so
        // nothing tells anybody to write one (D-043). If `check` looks at records and nothing
        // is too long, none is needed.
        let is_all_short = long.is_empty() && !are_others_long;
        let needs_init = !self.has_table || !self.has_baseline && !is_all_short;
        let left = match &after {
            Some(after) if !needs_init => {
                let new = after.since(&before, None);
                self.explain_errors(after, &new, is_known)
            }
            _ => None,
        };
        let missing = missing.borrow();
        let steps = [
            (!self.ignored.is_empty())
                .then(|| "Correct the .gitignore, as the warning says.".to_owned()),
            explain_other_logs(&others, &missing),
            self.explain_successors(),
            Some(self.explain_log(needs_init)),
            needs_init.then(|| self.explain_init(&long, are_others_long)),
            left,
            Some(
                "Run `loadline check`, and commit the new files. They have no `paths`, so `loadline \
                 context` finds each only for files that cite its ID. For others, add some to its \
                 frontmatter."
                    .to_owned(),
            ),
        ];
        let mut output = self.describe(&long, new_entries.len());
        output.push_str("\n\nWhat to do next:");
        for (index, step) in steps.into_iter().flatten().enumerate() {
            let _ = write!(output, "\n{}. {step}", index + 1);
        }
        Ok(Written {
            output,
            notes,
            is_changed: true,
        })
    }

    fn explain_refusal(&self, blockers: &[String]) -> String {
        let mut text = format!(
            "nothing was written, because this has to be settled in {} first:",
            self.path
        );
        for own in blockers.iter().take(MOST_BLOCKERS) {
            let _ = write!(text, "\n  {own}");
        }
        let mut lacking = self.without_status();
        let named: Vec<_> = lacking
            .by_ref()
            .take(MOST_NAMED)
            .map(|own| format!("{} on line {}", excerpt(&own.entry.id), own.entry.lines.0))
            .collect();
        if !named.is_empty() {
            let named = list_and_more(&named, lacking.count());
            let _ = write!(text, "\n  Without a status: {named}.");
        }
        if blockers.len() > MOST_BLOCKERS {
            let _ = write!(
                text,
                "\n  And {} more, which the same command without --write lists.",
                thousands(blockers.len() - MOST_BLOCKERS)
            );
        }
        text
    }

    /// Other documents with entries that no record has, each with their IDs, which have the
    /// prefixes of those that this writes.
    fn other_logs(&self, repo: &Repo, records: &Records) -> Vec<(FilePath, HashSet<String>)> {
        let written: HashSet<&str> = self
            .drafts
            .iter()
            .map(|own| own.entry.id.as_str())
            .collect();
        let prefixes = written.iter().filter_map(|own| own.split('-').next());
        let prefixes: HashSet<String> = prefixes.map(str::to_owned).collect();
        let is_missing = |id: &str| !written.contains(id) && !records.exists(id);
        let mut found = Vec::new();
        for (path, text) in documents(repo, records) {
            if path == self.path || !ids_in(&text, &prefixes).any(|(_, id)| is_missing(id)) {
                continue;
            }
            let entries = Split::new(&text, &self.types).entries.into_iter();
            let ids = entries.map(|own| own.id).filter(|own| is_missing(own));
            let ids: HashSet<_> = ids.collect();
            if !ids.is_empty() {
                found.push((path, ids));
            }
        }
        // One that repeats a few entries of another must not take their place.
        found.sort_by_key(|(_, ids)| Reverse(ids.len()));
        found
    }

    /// What `check` fails on, but for what is settled in another way. What is new is named
    /// in a warning.
    fn explain_errors(
        &self,
        after: &Report,
        new: &[&Finding],
        is_settled: impl Fn(&Finding) -> bool,
    ) -> Option<String> {
        let errors = after.findings();
        let errors = errors.filter(|own| own.severity() == Severity::Error && !is_settled(own));
        // A step before this deletes the log.
        let log = self.path.exact();
        let errors = errors.filter(|own| self.is_more_than_a_log() || own.path() != Some(&log));
        let is_new = |own: &&Finding| new.iter().any(|new| ptr::eq(*new, *own));
        let (new, old): (Vec<_>, Vec<_>) = errors.partition(is_new);
        let mut text = match (new.is_empty(), old.is_empty()) {
            (true, true) => return None,
            (false, true) => return Some("Correct each error in the warning.".to_owned()),
            (true, false) => "Correct this".to_owned(),
            (false, false) => "Correct each error in the warning, and this".to_owned(),
        };
        let mut found = Findings::default();
        old.into_iter().for_each(|own| found.add(own.clone()));
        let found = found.to_string();
        let found = found.trim_end().replace('\n', "\n     ");
        let _ = write!(
            text,
            ", on which `loadline check` failed before already:\n\n     {found}\n"
        );
        Some(text)
    }

    /// Says what was written.
    fn describe(&self, long: &[&Draft], new_entries: usize) -> String {
        let mut text = format!(
            "{} from {} written:",
            match self.drafts.len() {
                1 => "1 record".to_owned(),
                number => format!("{} records", thousands(number)),
            },
            self.path
        );
        self.add_records(&mut text, false);
        let mut remarks = Vec::new();
        let allowed: Vec<_> = long.iter().filter(|own| !own.is_outgrown).collect();
        if !allowed.is_empty() && self.has_baseline {
            let named = allowed.iter().take(MOST_NAMED);
            let named: Vec<_> = named
                .map(|own| {
                    format!(
                        "{} ({})",
                        excerpt(&own.entry.id),
                        count(own.tokens, "token")
                    )
                })
                .collect();
            remarks.push(format!(
                "Over their limits: {}. {BASELINE_FILE} has entries for them{}. They may stay as \
                 long as those say, but not grow.",
                list_and_more(&named, allowed.len() - named.len()),
                if new_entries == 0 { "" } else { " now" }
            ));
        }
        remarks.extend(self.explain_outgrown());
        self.add_what_to_know(&mut text, remarks);
        text
    }

    /// What `loadline init` is for here.
    fn explain_init(&self, long: &[&Draft], are_others_long: bool) -> String {
        let mut text = "Run `loadline init`, and do what it says.".to_owned();
        if !self.has_config {
            text.push_str(
                " It writes a config with which `loadline check` looks at every record, and at \
                 citations and links, or says what comes before that.",
            );
        } else if !self.has_table {
            text.push_str(
                " It has the line that makes `loadline check` look at every record, and at \
                 citations and links, and says what comes before that.",
            );
        }
        let named = match long.len() {
            0 if !are_others_long => None,
            1 if !are_others_long => Some("the record that is over the limit".to_owned()),
            number if !are_others_long => Some(format!(
                "the {} records that are over the limit",
                thousands(number)
            )),
            _ => Some("every file that is over its limit".to_owned()),
        };
        if let Some(named) = named.filter(|_| !self.has_baseline) {
            let also = if self.has_table { "" } else { "also " };
            let _ = write!(
                text,
                " It {also}writes {BASELINE_FILE}, so that {named} may stay as long as now, but not \
                 grow."
            );
        }
        text
    }

    /// Which records need one that says it replaced them.
    fn explain_successors(&self) -> Option<String> {
        let mut lacking = self.drafts.iter().filter(|own| own.lacks_successor);
        let first = lacking.clone().next()?;
        let mut text = format!(
            "Say which record replaced each one that is {SUPERSEDED}, because `loadline check` \
             fails until then. In the frontmatter of the newer one, add a line such as \
             `supersedes: [{}]`, with every ID that it replaced:",
            excerpt(&first.entry.id)
        );
        for own in lacking.by_ref().take(MOST_NAMED) {
            let prefix = own.entry.id.split('-').next().unwrap_or_default();
            let prefixes = HashSet::from([prefix.to_owned()]);
            let mut named: Vec<&str> = Vec::new();
            for (_, id) in ids_in(&own.moved.text, &prefixes) {
                if id != own.entry.id && !named.contains(&id) && named.len() < MOST_SUCCESSORS {
                    named.push(id);
                }
            }
            let _ = write!(
                text,
                "\n     {}: {}",
                excerpt(&own.entry.id),
                if named.is_empty() {
                    "its text names no other".to_owned()
                } else {
                    format!("its text names {}", named.join(", "))
                }
            );
        }
        let more = lacking.count();
        if more > 0 {
            let _ = write!(text, "\n     and {} more", thousands(more));
        }
        Some(text)
    }

    /// Whether it has to stay once its entries are records.
    fn is_more_than_a_log(&self) -> bool {
        let name = self.path.as_ref().file_name().unwrap_or_default();
        entry::is_entry(&self.path) || name.eq_ignore_ascii_case("README.md")
    }

    /// What to do with the log.
    fn explain_log(&self, needs_init: bool) -> String {
        if self.is_more_than_a_log() {
            return format!(
                "Look at the records, then remove the entries that they came from, and nothing \
                 else, from {}. It has not changed, so their IDs are in two places until then. \
                 Keep the file, because it is more than a log.",
                self.path
            );
        }
        let name = self.path.as_ref().file_name().unwrap_or_default();
        let find = how_to_find(&name.to_string_lossy());
        format!(
            "Look at the records, then delete {}. It has not changed, so its IDs are in two places \
             until then, and what is in no record would be lost. Links to it lead nowhere from then \
             on. {}{} names those in records, entry files and Markdown files with a limit.",
            self.path,
            match find {
                Some(command) => format!("{command} finds what mentions it, and "),
                None => String::new(),
            },
            if needs_init {
                "`loadline init`"
            } else {
                "`loadline check`"
            }
        )
    }
}

/// Names the logs that have the IDs which `check` misses.
fn explain_other_logs(
    logs: &[(FilePath, HashSet<String>)],
    missing: &HashSet<String>,
) -> Option<String> {
    let mut left: BTreeSet<&str> = missing.iter().map(String::as_str).collect();
    let number = left.len();
    let first = excerpt(left.first()?);
    let mut commands = Vec::new();
    for (path, ids) in logs {
        let before = left.len();
        left.retain(|own| !ids.contains(*own));
        if left.len() < before {
            commands.push(format!("\n     {}", import_command(path)));
        }
    }
    let more = commands.len().saturating_sub(MOST_LOGS);
    let (log, has) = match commands.len() {
        1 => ("this log", "has"),
        _ => ("these logs", "have"),
    };
    commands.truncate(MOST_LOGS);
    if more > 0 {
        commands.push(format!("\n     and {} more", thousands(more)));
    }
    Some(format!(
        "Import {log} too, which {has} {}, such as {first}. `loadline check` misses {} until \
         then. Without `--write`, it only shows what would become of it:\n{}\n",
        count(number, "cited ID"),
        if number == 1 { "it" } else { "them" },
        commands.concat()
    ))
}
