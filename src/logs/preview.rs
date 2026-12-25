//! Describes to a person which records a log would become, and what would be left.

use std::fmt::Write;

use super::label::TitleKind;
use super::split::RestKind;
use super::{Clash, Draft, Log};
use crate::records::SUPERSEDED;
use crate::text::{count, excerpt, list_at_most, printable, thousands};

/// The most IDs or lines that a sentence names. The rest are counted, and each of these
/// records says the same in its own line.
const MOST_NAMED: usize = 20;

impl Log {
    /// What would be written, one line for each record, and all that needs attention.
    /// It is safe to print.
    pub fn to_text(&self) -> String {
        let mut text = format!(
            "{} has {} that would become {}. Nothing was written.",
            self.path,
            if self.drafts.len() == 1 {
                "1 entry".to_owned()
            } else {
                format!("{} entries", thousands(self.drafts.len()))
            },
            if self.drafts.len() == 1 {
                "a record"
            } else {
                "records"
            }
        );
        self.add_records(&mut text);
        add_list(
            &mut text,
            "To settle before it can be split:",
            self.blockers(),
        );
        add_list(&mut text, "To know:", self.remarks());
        self.add_rest(&mut text);
        for gap in &self.gaps {
            let _ = write!(text, "\n\n{gap}");
        }
        text
    }

    /// Lists the records of each type and status in the order of the config, first
    /// those without a status.
    fn add_records(&self, text: &mut String) {
        let mut groups: Vec<Vec<&Draft>> = Vec::new();
        let starts: Vec<usize> = self
            .types
            .iter()
            .scan(0, |start, own| {
                let own_start = *start;
                *start += own.statuses.len() + 1;
                Some(own_start)
            })
            .collect();
        for draft in &self.drafts {
            let entry = &draft.entry;
            let statuses = &self.types[entry.record_type].statuses;
            let status = entry.status.as_ref();
            let own = status.and_then(|status| statuses.iter().position(|(_, own)| own == status));
            let group = starts[entry.record_type] + own.map_or(0, |own| own + 1);
            if groups.len() <= group {
                groups.resize_with(group + 1, Vec::new);
            }
            groups[group].push(draft);
        }
        for group in groups.iter().filter(|own| !own.is_empty()) {
            let own_type = &self.types[group[0].entry.record_type];
            let status = match &group[0].entry.status {
                Some(status) => excerpt(status),
                None => "no status".to_owned(),
            };
            let _ = write!(
                text,
                "\n\n{}, {status}: {} in {}",
                own_type.name,
                thousands(group.len()),
                excerpt(&own_type.folder)
            );
            for draft in group {
                let name = draft.path.as_ref().file_name().unwrap_or_default();
                let _ = write!(
                    text,
                    "\n  {}: {} ({}{}{})",
                    printable(&name.to_string_lossy()),
                    excerpt(&draft.entry.title.text),
                    count(draft.tokens, "token"),
                    if draft.tokens > self.limit {
                        ", over the limit"
                    } else {
                        ""
                    },
                    match &draft.entry.date {
                        Some(date) => format!(", {date}"),
                        None => String::new(),
                    }
                );
            }
        }
    }

    /// What keeps entries from becoming records.
    fn blockers(&self) -> Vec<String> {
        let mut found = Vec::new();
        for (position, own_type) in self.types.iter().enumerate() {
            let own = self.drafts.iter().map(|own| &own.entry);
            let own = own.filter(|own| own.record_type == position && own.status.is_none());
            let number = own.count();
            if number == 0 {
                continue;
            }
            let statuses = list_at_most(MOST_NAMED, &own_type.statuses, |(_, own)| {
                format!("`{}`", excerpt(own))
            });
            found.push(format!(
                "{} of the type `{}` {} no status, because the nearest heading above does not name \
                 one. Give all of them one with --status, or add headings to the log. The type has \
                 {statuses}.",
                thousands(number),
                own_type.name,
                if number == 1 { "has" } else { "have" }
            ));
        }
        for Draft {
            entry, path, clash, ..
        } in &self.drafts
        {
            let line = entry.lines.0;
            let id = excerpt(&entry.id);
            found.extend(clash.as_ref().map(|clash| match clash {
                Clash::Repeated(first) => format!(
                    "{id} on line {line} is on line {first} too. Give one of them another ID in \
                     the log, and correct what cites it."
                ),
                Clash::Taken(file) => {
                    format!("{id} on line {line} is the ID of {file} already.")
                }
                Clash::Blocked(reason) => format!(
                    "{id} on line {line} would become {path}, but {reason}. Move or correct that \
                     first."
                ),
            }));
        }
        found
    }

    /// What somebody may not expect.
    fn remarks(&self) -> Vec<String> {
        let mut found = Vec::new();
        let ids = |own: &[&Draft]| list_at_most(MOST_NAMED, own, |own| excerpt(&own.entry.id));
        let find = |is_meant: &dyn Fn(&Draft) -> bool| -> Vec<&Draft> {
            self.drafts.iter().filter(|own| is_meant(own)).collect()
        };
        let long = find(&|own| own.tokens > self.limit);
        if !long.is_empty() {
            found.push(format!(
                "{} over the limit of {} for a record: {}.",
                if long.len() == 1 {
                    "1 is".to_owned()
                } else {
                    format!("{} are", thousands(long.len()))
                },
                count(self.limit, "token"),
                ids(&long)
            ));
        }
        let superseded = find(&|own| own.lacks_successor);
        if !superseded.is_empty() {
            found.push(format!(
                "`loadline check` fails on a record that is {SUPERSEDED} until the one that \
                 replaced it has its ID in `supersedes`, which has to be added by hand: {}.",
                ids(&superseded)
            ));
        }
        let changed = find(&|own| own.entry.title.kind == TitleKind::Changed);
        if !changed.is_empty() {
            found.push(format!(
                "The title is longer in the log, or has a link or something else that a title cannot \
                 hold. The text of the record starts with all of it: {}.",
                ids(&changed)
            ));
        }
        let missing = find(&|own| own.entry.title.kind == TitleKind::Missing);
        if !missing.is_empty() {
            found.push(format!(
                "No title comes after the ID, so the ID stands in for it: {}.",
                ids(&missing)
            ));
        }
        if self.has_unused_status {
            found.push(
                "--status changes nothing, because the headings give every entry one.".to_owned(),
            );
        }
        for (prefix, own) in &self.split.unknown {
            // One alone is more likely something like `RFC-2119`.
            if own.number > 1 {
                found.push(format!(
                    "{} headings or items start like {} on line {}, but no type of record has the \
                     prefix `{prefix}`.",
                    thousands(own.number),
                    excerpt(&own.id),
                    own.line
                ));
            }
        }
        found
    }

    /// Lists the lines that belong to no record, starting with those that may have been
    /// meant as entries.
    fn add_rest(&self, text: &mut String) {
        let rest = &self.split.rest;
        let refused = rest.iter().filter_map(|own| match &own.kind {
            RestKind::Refused(reason) => Some(format!(
                "{}: {reason}: {}",
                in_words(own.lines),
                self.first_line(&own.range)
            )),
            _ => None,
        });
        let strays = self.split.strays.iter().map(|own| {
            let place = match own.entry {
                Some(entry) => format!(
                    "it is in the text of {}",
                    excerpt(&self.drafts[entry].entry.id)
                ),
                None => "it is not in a heading or a list, or is in code or a quote".to_owned(),
            };
            format!(
                "line {}: {} has no entry, and {place}.",
                own.line,
                excerpt(&own.id)
            )
        });
        let almost = refused.chain(strays).collect();
        add_list(text, "Like entries, but not split:", almost);

        let other = rest.iter().filter(|own| own.kind == RestKind::Text);
        let other: Vec<_> = other
            .map(|own| format!("{}: {}", in_words(own.lines), self.first_line(&own.range)))
            .collect();
        let headings: Vec<_> = rest
            .iter()
            .filter(|own| {
                let kinds = [RestKind::Heading, RestKind::Rule, RestKind::Frontmatter];
                kinds.contains(&own.kind)
            })
            .map(|own| own.lines.0)
            .collect();
        add_list(text, "In no record, so only in the log:", other);
        if !headings.is_empty() {
            let _ = write!(
                text,
                "\n\nThe headings of the log and its sections, and what separates entries, are in \
                 no record either ({} {}).",
                if headings.len() == 1 { "line" } else { "lines" },
                list_at_most(MOST_NAMED, &headings, |&line| thousands(line))
            );
        }
    }

    /// The start of the first line of a range.
    fn first_line(&self, range: &std::ops::Range<usize>) -> String {
        let own = self.text[range.clone()].trim();
        let own = own.trim_start_matches('\u{feff}');
        excerpt(own.lines().next().unwrap_or_default().trim_end())
    }
}

fn add_list(text: &mut String, heading: &str, items: Vec<String>) {
    if !items.is_empty() {
        let _ = write!(text, "\n\n{heading}");
        for item in items {
            let _ = write!(text, "\n  {item}");
        }
    }
}

fn in_words((first, last): (usize, usize)) -> String {
    if first == last {
        format!("line {first}")
    } else {
        format!("lines {first}-{last}")
    }
}
