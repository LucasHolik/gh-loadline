//! Writes the records that a log would become, and says what to do next.

use std::collections::HashSet;
use std::fmt::Write;
use std::path::Path;

use super::preview::{MOST_NAMED, entries};
use super::{Draft, Log};
use crate::check;
use crate::citations::ids_in;
use crate::config::{BASELINE_FILE, Config, FILE as CONFIG_FILE};
use crate::findings::{Finding, Kind};
use crate::measure::Measured;
use crate::records::{Records, SUPERSEDED};
use crate::repo::{Change, FilePath, Repo};
use crate::text::{count, excerpt, how_to_find, list_and_more, thousands};
use crate::writing::{self, Target, Written};

/// The most things to settle that the error names. The preview has all of them.
const MOST_BLOCKERS: usize = 20;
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
        let is_known = |finding: &Finding| {
            let paths = match finding.kind() {
                Kind::RecordSupersededByNone => &superseded,
                Kind::FileOverLimit if is_long_known => &long_paths,
                _ => return false,
            };
            finding.path().is_some_and(|own| paths.contains(own))
        };
        let before = check::run(repo, config, records, false);
        let notes = writing::write(repo, &before, &targets, &changes, is_known)?;
        let is_checked = config.record_limit().is_some();
        let errors = (!is_checked).then(|| writing::errors_once_checked(is_known));
        Ok(Written {
            output: self.describe(
                config,
                &long,
                before.files().iter().any(Measured::is_over),
                new_entries.len(),
                errors.flatten(),
            ),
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

    /// Says what was written, and what is left to do. `are_others_long` says whether a file
    /// that was there before is over its limit.
    fn describe(
        &self,
        config: &Config,
        long: &[&Draft],
        are_others_long: bool,
        new_entries: usize,
        errors: Option<String>,
    ) -> String {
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
        text.push_str("\n\nWhat to do next:");
        // `init` never changes a config, so a person has to add the table to one. Without one,
        // it writes the table, unless `check` would fail with it, so it comes last.
        let has_table = config.record_limit().is_some();
        let table = (self.has_config && !has_table).then(explain_table);
        let has_table_first = table.is_some();
        // A baseline that somebody wrote by hand would keep `init` from accepting the other
        // files that are too long already, so nothing tells anybody to write one (D-043). If
        // `check` looks at records and nothing is too long, none is needed.
        let is_all_short = long.is_empty() && !are_others_long;
        let needs_init = !self.has_config || !self.has_baseline && !(has_table && is_all_short);
        let errors = errors.map(|errors| {
            let errors = errors.replace('\n', "\n     ");
            let when = if has_table_first {
                "from then on"
            } else {
                "once it looks at records"
            };
            format!("Correct this, on which `loadline check` fails {when}:\n\n     {errors}\n")
        });
        let steps = [
            table,
            errors,
            self.explain_successors(),
            Some(self.explain_log(needs_init)),
            needs_init.then(|| self.explain_init(long, are_others_long)),
            Some("Run `loadline check`, and commit the new files.".to_owned()),
        ];
        for (index, step) in steps.into_iter().flatten().enumerate() {
            let _ = write!(text, "\n{}. {step}", index + 1);
        }
        text
    }

    /// What `loadline init` is for here.
    fn explain_init(&self, long: &[&Draft], are_others_long: bool) -> String {
        let mut text = "Run `loadline init`, and do what it says.".to_owned();
        if !self.has_config {
            text.push_str(
                " It writes a config with which `loadline check` looks at every record, and at \
                 citations and links.",
            );
        }
        if !self.has_baseline {
            let also = if self.has_config { "" } else { "also " };
            let named = match long.len() {
                1 if !are_others_long => "the record that is over the limit".to_owned(),
                number if number > 1 && !are_others_long => {
                    format!("the {} records that are over the limit", thousands(number))
                }
                _ => "every file that is over its limit".to_owned(),
            };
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

    /// What to do with the log.
    fn explain_log(&self, needs_init: bool) -> String {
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

/// How to turn on the checks of records in a config that has no table for them.
fn explain_table() -> String {
    format!(
        "Add this line at the end of {CONFIG_FILE}, and `loadline check` looks at every record, and \
         at citations and links:\n\n     [records]\n"
    )
}
