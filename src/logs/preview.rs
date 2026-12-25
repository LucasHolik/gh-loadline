//! Describes to a person which records a log would become, and what would be left.

use std::fmt::Write;

use super::label::TitleKind;
use super::split::RestKind;
use super::{Clash, Draft, Log, without_status};
use crate::config::{Group, RecordType};
use crate::records::SUPERSEDED;
use crate::text::{count, excerpt, list_at_most, list_in_words, printable, thousands};

/// The most IDs or lines that a sentence names. The rest are counted, and each of these
/// records says the same in its own line.
const MOST_NAMED: usize = 20;

/// Says how all entries without a status can get one, given their types and the deepest
/// level at which a heading can do that for all of them.
pub fn how_to_give_a_status(types: &[&RecordType], level: u8) -> String {
    let Some((first, others)) = types.split_first() else {
        return String::new();
    };
    let has = |own: &RecordType, status: &str| own.group_of(status).is_some();
    let mut shared = first.statuses.clone();
    shared.retain(|(_, status)| others.iter().all(|own| has(own, status)));
    let shared = list_at_most(MOST_NAMED, &shared, |(_, own)| {
        format!("`{}`", excerpt(own))
    });
    // One that is not open is what a log most often has.
    let settled = first.statuses.iter().find(|(own, _)| *own != Group::Open);
    let example = settled.or(first.statuses.first());
    let heading = format!(
        "a heading such as `{} {}` above those of the type `{}`",
        // One level is most often the title of the log.
        "#".repeat(level.min(2).into()),
        excerpt(example.map_or("open", |(_, own)| own)),
        first.name
    );
    if others.is_empty() {
        return format!(
            "Give all of them one with --status, or add {heading}. The type has {shared}."
        );
    }
    let types = list_in_words(types, |own| format!("`{}`", own.name));
    let types = format!("The entries without one are of the types {types}");
    if shared.is_empty() {
        format!("{types}, which share no status, so --status cannot give them one. Add {heading}.")
    } else {
        format!(
            "{types}, so --status has to be one that all of these have: {shared}. For any other, \
             add {heading}."
        )
    }
}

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
        let (lacking, level) =
            without_status(&self.types, self.drafts.iter().map(|own| &own.entry));
        if !lacking.is_empty() {
            let own = self.drafts.iter();
            let number = own.filter(|own| own.entry.status.is_none()).count();
            found.push(format!(
                "{} no status, because the headings above do not name one. {}",
                if number == 1 {
                    "1 entry has".to_owned()
                } else {
                    format!("{} entries have", thousands(number))
                },
                how_to_give_a_status(&lacking, level)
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
                    format!(
                        "{id} on line {line} is the ID of {file} already. If they are the same, \
                         remove one of them. If not, give the entry another ID in the log, and \
                         correct what cites it."
                    )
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
                "The title is longer in the log, or there is a link, a box to tick or something else \
                 that a title cannot hold. The text of the record starts with all of it: {}.",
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
        add_list(text, "Like entries, but not split:", refused.collect());
        // A table may have hundreds.
        let strays = self
            .split
            .strays
            .chunk_by(|one, next| one.place == next.place);
        let strays = strays.map(|own| {
            format!(
                "{}: {}, {}",
                in_words((own[0].line, own[own.len() - 1].line)),
                list_at_most(MOST_NAMED, own, |own| excerpt(&own.id)),
                own[0].place
            )
        });
        add_list(
            text,
            "IDs that have no entry in this log. If one should, start a heading with it, or an \
             item outside other entries:",
            strays.collect(),
        );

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
