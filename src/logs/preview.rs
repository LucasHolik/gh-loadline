//! Describes to a person which records a log would become, and what would be left.

use std::collections::{HashMap, HashSet};
use std::fmt::Write;

use super::label::TitleKind;
use super::moved::Note;
use super::split::{Entry, RestKind, Underlined};
use super::status::Said;
use super::{Clash, Draft, Log, without_status};
use crate::config::{BASELINE_FILE, Group, RecordType};
use crate::records::SUPERSEDED;
use crate::repo::FilePath;
use crate::text::{count, excerpt, list, list_at_most, list_in_words, printable, thousands};

/// The most IDs or lines that a sentence names. The rest are counted, and each of these
/// records says the same in its own line.
pub const MOST_NAMED: usize = 20;
/// The most corrections of links that are shown. Most logs have a few that come often.
const MOST_CORRECTIONS: usize = 30;
/// The most headings that give no status that are named.
const MOST_HEADINGS: usize = 5;
/// The most different things that entries say about their status that are shown. All entries
/// are named with them and for the rest, because nothing else does once the records are written.
const MOST_SAID: usize = 100;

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
        let (new, old) = (self.drafts.len(), self.imported.len());
        let mut text = format!(
            "{} has {}. Nothing was written.",
            self.path,
            match (new, old) {
                (0, 1) => "1 entry, which is a record already".to_owned(),
                (0, _) => format!("{}, which are all records already", entries(old)),
                (1, 0) => "1 entry that would become a record".to_owned(),
                (_, 0) => format!("{} that would become records", entries(new)),
                _ => format!(
                    "{}, of which {} would become {}",
                    entries(new + old),
                    thousands(new),
                    if new == 1 { "a record" } else { "records" }
                ),
            }
        );
        self.add_records(&mut text, true);
        let blockers = self.blockers();
        let is_ready = blockers.is_empty();
        add_list(&mut text, "To settle before it can be split:", blockers);
        let mut remarks = self.explain_long();
        remarks.extend(self.explain_superseded());
        remarks.extend(self.explain_ignored());
        self.add_what_to_know(&mut text, remarks);
        text.push_str("\n\n");
        text.push_str(match (new, is_ready) {
            (0, true) => "There is nothing to write.",
            (_, true) => "To write the records, add --write to the same command.",
            _ => "Once that is settled, add --write to the same command to write the records.",
        });
        text
    }

    /// Adds what is the same before and after the records are written, after these
    /// remarks.
    pub fn add_what_to_know(&self, text: &mut String, mut remarks: Vec<String>) {
        remarks.extend(self.remarks());
        add_list(text, "To know:", remarks);
        self.add_corrections(text);
        self.add_rest(text);
        for gap in &self.gaps {
            let _ = write!(text, "\n\n{gap}");
        }
    }

    /// Lists the records of each type and status in the order of the config, first
    /// those without a status. Without their names, there is one line for each status.
    pub fn add_records(&self, text: &mut String, has_names: bool) {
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
            text.push_str(if has_names { "\n\n" } else { "\n  " });
            let _ = write!(
                text,
                "{}, {status}: {} in {}",
                own_type.name,
                thousands(group.len()),
                excerpt(&own_type.folder)
            );
            for draft in group.iter().filter(|_| has_names) {
                let name = draft.path.as_ref().file_name().unwrap_or_default();
                let _ = write!(
                    text,
                    "\n  {}: {} ({}{}{}){}",
                    printable(&name.to_string_lossy()),
                    excerpt(&draft.entry.title.text),
                    count(draft.tokens, "token"),
                    if draft.is_over() {
                        ", over the limit"
                    } else {
                        ""
                    },
                    match &draft.entry.date {
                        Some(date) => format!(", {date}"),
                        None => String::new(),
                    },
                    match draft.entry.says_else().first() {
                        Some(said) => format!(", says \"{}\"", excerpt(&said.words)),
                        None => String::new(),
                    }
                );
            }
        }
    }

    /// What keeps entries from becoming records, each with what to do.
    pub fn blockers(&self) -> Vec<String> {
        let underlined = self.split.underlined.iter();
        let mut found: Vec<_> = underlined.map(|own| self.explain_underlined(own)).collect();
        let without = || self.without_status().map(|own| &own.entry);
        let (lacking, level) = without_status(&self.types, without());
        if !lacking.is_empty() {
            let number = without().count();
            let misread = without().find_map(|own| Some((own, own.misread?)));
            let hint = misread.map(|(entry, (first, last))| {
                format!(
                    " The text on {} counts as a heading above {}, because of line {last}. If it is \
                     none, a blank line above line {last} makes it text again.",
                    // A line may end with a carriage return alone, which counts as none.
                    in_words((first, (last - 1).max(first))),
                    excerpt(&entry.id)
                )
            });
            found.push(format!(
                "{} no status, because {}{} {}",
                if number == 1 {
                    "1 entry has".to_owned()
                } else {
                    format!("{} entries have", thousands(number))
                },
                self.explain_headings(without()),
                hint.unwrap_or_default(),
                how_to_give_a_status(&lacking, level)
            ));
        }
        // One thing that is wrong with a folder keeps all records out of it.
        let mut folders: Vec<(&str, Vec<&Draft>)> = Vec::new();
        let mut unseen = Vec::new();
        for draft in &self.drafts {
            let Some(clash) = &draft.clash else {
                continue;
            };
            let line = draft.entry.lines.0;
            let id = excerpt(&draft.entry.id);
            found.push(match clash {
                Clash::Repeated(first) => format!(
                    "{id} on line {line} is on line {first} too. Give one of them another ID in \
                     the log, and correct what cites it."
                ),
                Clash::Taken(file) => {
                    format!(
                        "{id} on line {line} is the ID of {file} already. If it was imported \
                         before, that file has all of its text, and only the file has changed \
                         since, remove the entry from the log. If the log is right, remove that \
                         file. If they are different things, give the entry another ID in the log, \
                         and correct what cites it."
                    )
                }
                Clash::Blocked(reason) => format!(
                    "{id} on line {line} would become {}, but {reason}. Move or correct that \
                     first.",
                    draft.path
                ),
                Clash::Exists => format!(
                    "{id} on line {line} would become {}, but it exists already. Move or correct \
                     that first.",
                    draft.path
                ),
                Clash::Unseen => {
                    unseen.push(draft);
                    continue;
                }
                Clash::BlockedFolder(reason) => {
                    match folders.iter_mut().find(|(own, _)| own == reason) {
                        Some((_, drafts)) => drafts.push(draft),
                        None => folders.push((reason, vec![draft])),
                    }
                    continue;
                }
            });
        }
        found.extend(explain_unseen(&unseen));
        found.extend(folders.into_iter().map(|(reason, drafts)| {
            format!(
                "{} cannot be written. {} {reason}",
                count(drafts.len(), "record"),
                drafts[0].path
            )
        }));
        found
    }

    /// Completes "because" with the headings above these entries, which give them no status.
    fn explain_headings<'e>(&self, entries: impl Iterator<Item = &'e Entry>) -> String {
        let all = entries.flat_map(|own| &own.above);
        let mut all: Vec<_> = all.map(|own| (own.line, own)).collect();
        all.sort_by_key(|(line, _)| *line);
        all.dedup_by_key(|(line, _)| *line);
        // Nobody expects a status from the title of the log, unless it is all there is.
        if all.iter().any(|(_, own)| !own.is_title) {
            all.retain(|(_, own)| !own.is_title);
        }
        if all.is_empty() {
            return "the headings above do not name one.".to_owned();
        }
        let named = list_at_most(MOST_HEADINGS, &all, |(line, own)| {
            let marks = "#".repeat(own.level.into());
            format!("\"{marks} {}\" on line {line}", self.first_line(&own.text))
        });
        format!(
            "{}. A heading gives one if it is a status of the type, alone or before a word such as \
             `bugs`, with at most a number or a date in brackets after it.",
            if all.len() == 1 {
                format!("the heading {named} gives none")
            } else {
                format!("these headings give none: {named}")
            }
        )
    }

    /// Quotes what looks like another status than the one that an entry gets, because nobody
    /// may notice that later.
    fn explain_said(&self) -> Option<String> {
        let mut found: Vec<(&Said, Vec<&str>)> = Vec::new();
        let mut positions = HashMap::new();
        for entry in self.drafts.iter().map(|own| &own.entry) {
            for said in entry.says_else() {
                let position = *positions.entry(&said.words).or_insert(found.len());
                if position == found.len() {
                    found.push((said, Vec::new()));
                }
                found[position].1.push(&entry.id);
            }
        }
        if found.is_empty() {
            // Letters that English does not have show best that this matters.
            let is_other = |own: char| own.is_alphabetic() && !own.is_ascii();
            let matters = self.needs_given_status == Some(true) && self.text.contains(is_other);
            return matters.then(|| {
                "Nothing in the entries looks like another status than the one that --status \
                 gives, but only English words are known."
                    .to_owned()
            });
        }
        // These are the surest ones, so they come before any that are only counted.
        found.sort_by_key(|(said, _)| said.denial().is_none());
        let start = "These look like another status than the one that the entry gets, so \
                     compare the two. Only a heading above decides, or a line such as `Status: \
                     open` with nothing else on it, if the entry has one such line. Only English \
                     words are known:";
        let mut text = start.to_owned();
        for (said, ids) in found.iter().take(MOST_SAID) {
            let _ = write!(
                text,
                "\n    \"{}\": {}",
                excerpt(&said.words),
                name_all(ids)
            );
        }
        if let Some(left @ [_, ..]) = found.get(MOST_SAID..) {
            let ids = left.iter().flat_map(|(_, ids)| ids).copied();
            let mut seen = HashSet::new();
            let ids: Vec<_> = ids.filter(|own| seen.insert(*own)).collect();
            let _ = write!(
                text,
                "\n    and {} more: {}",
                thousands(left.len()),
                name_all(&ids)
            );
        }
        Some(text)
    }

    /// The entries that lack a status, but for those that may have one as soon as something
    /// above them is settled.
    pub(super) fn without_status(&self) -> impl Iterator<Item = &Draft> {
        let end = self.split.doubtful_from();
        let is_meant = move |own: &Entry| own.status.is_none() && own.range.start < end;
        self.drafts.iter().filter(move |own| is_meant(&own.entry))
    }

    /// Names a heading that may be text, with a way out for each case.
    fn explain_underlined(&self, own: &Underlined) -> String {
        let (first, last) = own.lines;
        let (what, others, one) = if own.is_entry {
            ("an entry", "entries", "an entry")
        } else {
            ("the status of what is below it", "statuses", "a status")
        };
        let (others_are, remove) = match &*own.marks {
            "-" => (
                "are items of a list".to_owned(),
                format!("remove line {last}, and put two spaces before each line of its text"),
            ),
            marks => (
                format!("start with `{marks}`"),
                format!("and remove line {last}"),
            ),
        };
        format!(
            "The text on {} starts with \"{}\" and would be {what}, but only because line {last} \
             below it makes it a heading. Other {others}, such as the one on line {}, {others_are}. \
             If it is text, put a blank line above line {last}. If it is {one}, write it on one line \
             with `{} ` before it, {remove}.",
            // A line may end with a carriage return alone, which counts as none.
            in_words((first, (last - 1).max(first))),
            self.first_line(&own.range),
            own.other,
            own.marks,
        )
    }

    /// The records that are over their limits, and what happens to them.
    fn explain_long(&self) -> Vec<String> {
        let long: Vec<_> = self.drafts.iter().filter(|own| own.is_over()).collect();
        let Some(first) = long.first() else {
            return Vec::new();
        };
        let are = match long.len() {
            1 => "1 is".to_owned(),
            more => format!("{} are", thousands(more)),
        };
        let is_same = long.iter().all(|own| own.limit == first.limit);
        let lacking = long.iter().filter(|own| own.allowed.is_none()).count();
        let mut remarks = vec![
            if is_same {
                let ids = list_at_most(MOST_NAMED, &long, |own| excerpt(&own.entry.id));
                let limit = count(first.limit, "token");
                format!("{are} over the limit of {limit} for a record: {ids}.")
            } else {
                let ids = list_at_most(MOST_NAMED, &long, |own| {
                    format!("{} ({})", excerpt(&own.entry.id), thousands(own.limit))
                });
                format!("{are} over the limits that loadline.toml sets for these files: {ids}.")
            },
            if lacking == 0 {
                format!("{BASELINE_FILE} has entries for these already, which stay as they are.")
            } else if self.has_baseline {
                format!(
                    "Each of these{} gets an entry in {BASELINE_FILE}, because the text was there \
                     before. It may stay as long as it is then, but not grow.",
                    if lacking < long.len() {
                        " that has none"
                    } else {
                        ""
                    }
                )
            } else {
                format!(
                    "`loadline check` fails on those that are too long{}. If they should stay as \
                     they are, run `loadline init` afterwards, which has room for them.",
                    if self.has_table {
                        ""
                    } else {
                        " once it looks at records"
                    }
                )
            },
        ];
        remarks.extend(self.explain_outgrown());
        remarks
    }

    /// The records that the baseline allows less than they have.
    pub fn explain_outgrown(&self) -> Option<String> {
        let outgrown: Vec<_> = self.drafts.iter().filter(|own| own.is_outgrown).collect();
        let named = list_at_most(MOST_NAMED, &outgrown, |own| {
            let most = thousands(own.allowed.unwrap_or_default());
            let id = excerpt(&own.entry.id);
            format!("{id} ({}, not {most})", count(own.tokens, "token"))
        });
        (!outgrown.is_empty()).then(|| {
            format!(
                "The entries that {BASELINE_FILE} has for these are too small: {named}. `loadline \
                 check` fails on them until they are shorter, or somebody corrects the entries."
            )
        })
    }

    fn explain_superseded(&self) -> Option<String> {
        let superseded: Vec<_> = self
            .drafts
            .iter()
            .filter(|own| own.lacks_successor)
            .collect();
        (!superseded.is_empty()).then(|| {
            format!(
                "`loadline check` fails on a record that is {SUPERSEDED} until the one that \
                 replaced it has its ID in `supersedes`, which has to be added by hand: {}.",
                list_at_most(MOST_NAMED, &superseded, |own| excerpt(&own.entry.id))
            )
        })
    }

    fn explain_ignored(&self) -> Option<String> {
        let unseen = self.drafts.iter();
        let unseen = unseen.filter(|own| matches!(own.clash, Some(Clash::Unseen)));
        let unseen: HashSet<_> = unseen.map(|own| &own.path).collect();
        let paths = self.ignored.iter().filter(|own| !unseen.contains(own));
        let paths: Vec<_> = paths.cloned().collect();
        (!paths.is_empty()).then(|| {
            format!(
                "Git ignores {}, so nobody else would get what is written there. Correct the \
                 .gitignore first.",
                list_in_words(&paths, FilePath::to_string)
            )
        })
    }

    /// What somebody may not expect.
    fn remarks(&self) -> Vec<String> {
        let mut found = Vec::new();
        let ids = |own: &[&Draft]| list_at_most(MOST_NAMED, own, |own| excerpt(&own.entry.id));
        let find = |is_meant: &dyn Fn(&Draft) -> bool| -> Vec<&Draft> {
            self.drafts.iter().filter(|own| is_meant(own)).collect()
        };
        if !self.imported.is_empty() && !self.drafts.is_empty() {
            found.push(format!(
                "{}: {}.",
                match self.imported.len() {
                    1 => "1 entry is a record already, with the same text, and stays as it is"
                        .to_owned(),
                    number => format!(
                        "{} are records already, with the same text, and stay as they are",
                        entries(number)
                    ),
                },
                list_at_most(MOST_NAMED, &self.imported, |own| excerpt(own))
            ));
        }
        found.extend(self.explain_said());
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
        if self.needs_given_status == Some(false) {
            found.push(
                "--status changes nothing, because every entry has one without it.".to_owned(),
            );
        }
        found.extend(self.explain_links());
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

    /// What somebody has to know about links, one line for each kind of thing.
    fn explain_links(&self) -> Vec<String> {
        let explain = |note| match note {
            Note::LeadsToLog => {
                "These links lead to the log itself, so they lead nowhere once it is gone"
            }
            Note::Added => {
                "What defines these is elsewhere in the log, so the text of the record ends with a \
                 copy of it"
            }
            Note::OwnDefinition => {
                "The log defines each of these more than once, and there only the first counts. In \
                 the record its own does, which leads elsewhere"
            }
            Note::Footnote => {
                "These footnotes are elsewhere in the log. Copy them to the records by hand"
            }
            Note::Html => "These links are in HTML, where they are not corrected. Do that by hand",
            Note::NotCorrected => "These links cannot be corrected. Do that by hand",
            Note::ReadsDifferently => {
                "Without the rest of the log, each of these becomes a link or is no longer one. \
                 Compare the records with the log"
            }
        };
        let mut kinds: Vec<Note> = self
            .drafts
            .iter()
            .flat_map(|own| own.moved.notes.iter().map(|(note, _)| *note))
            .collect();
        kinds.sort_unstable();
        kinds.dedup();
        let kinds = kinds.into_iter().map(|kind| {
            let found = self.drafts.iter().filter_map(|own| {
                let notes = own.moved.notes.iter().filter(|(note, _)| *note == kind);
                let links: Vec<_> = notes.map(|(_, link)| link).collect();
                let id = excerpt(&own.entry.id);
                (!links.is_empty()).then(|| format!("{id} ({})", list(&links, |own| excerpt(own))))
            });
            let found: Vec<_> = found.collect();
            format!(
                "{}: {}.",
                explain(kind),
                list_at_most(MOST_NAMED, &found, String::clone)
            )
        });
        kinds.collect()
    }

    /// Shows how links are corrected, each way once.
    fn add_corrections(&self, text: &mut String) {
        let mut found: Vec<(&(String, String), usize)> = Vec::new();
        let mut positions = HashMap::new();
        for own in self.drafts.iter().flat_map(|own| &own.moved.corrected) {
            let position = *positions.entry(own).or_insert(found.len());
            match found.get_mut(position) {
                Some((_, times)) => *times += 1,
                None => found.push((own, 1)),
            }
        }
        if found.is_empty() {
            return;
        }
        let _ = write!(
            text,
            "\n\nLinks are relative to the log, so these are corrected for the records:"
        );
        for ((old, new), times) in found.iter().take(MOST_CORRECTIONS) {
            let _ = write!(text, "\n  {} becomes {}", excerpt(old), excerpt(new));
            if *times > 1 {
                let _ = write!(text, " ({} times)", thousands(*times));
            }
        }
        if found.len() > MOST_CORRECTIONS {
            let more = &found[MOST_CORRECTIONS..];
            let _ = write!(
                text,
                "\n  and {} more, {} in all",
                thousands(more.len()),
                count(found.iter().map(|(_, times)| times).sum(), "link")
            );
        }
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

        // Whoever deletes the log must have seen where all of its words are. Only the lines
        // in `headings` have none that matter.
        let mut other = Vec::new();
        let mut headings = Vec::new();
        for own in rest {
            let what = match own.kind {
                RestKind::Text | RestKind::Section => "",
                RestKind::Underlined => ", read as a heading",
                RestKind::Frontmatter => ", the frontmatter",
                RestKind::Heading | RestKind::Rule => {
                    headings.push(own.lines.0);
                    continue;
                }
                RestKind::Blank | RestKind::OwnBlock | RestKind::Refused(_) => continue,
            };
            let words = if own.kind == RestKind::Frontmatter {
                let mut lines = self.text[own.range.clone()].lines().skip(1).map(str::trim);
                let first = lines.find(|own| !["", "---"].contains(own));
                excerpt(first.unwrap_or("nothing"))
            } else {
                self.first_line(&own.range)
            };
            other.push(format!("{}{what}: {words}", in_words(own.lines)));
        }
        if rest.iter().any(|own| own.kind == RestKind::Underlined) {
            other.push(
                "Markdown reads text as a heading if a line such as `---` is right below it. A \
                 blank line above that line makes it text again."
                    .to_owned(),
            );
        }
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

/// Says why these files are there, but are no records.
fn explain_unseen(drafts: &[&Draft]) -> Option<String> {
    let first = drafts.first()?;
    let path = first.path.to_string();
    let is_plain = |own: char| own.is_alphanumeric() || "-_./".contains(own);
    let rule = if path.chars().all(is_plain) {
        format!("`git check-ignore -v {path}` names the line that does it.")
    } else {
        String::new()
    };
    let (files, them, are) = match drafts.len() {
        1 => (format!("{path} is"), "it", "it is"),
        number => (
            format!("{} files such as {path} are", thousands(number)),
            "them",
            "they are",
        ),
    };
    Some(format!(
        "{files} there already, perhaps from an earlier import, but Git ignores {them}. So {are} no \
         record for Loadline, and nobody else gets {them}. Correct the .gitignore, and run this \
         again. {rule}"
    ))
}

fn name_all(ids: &[&str]) -> String {
    let ids: Vec<_> = ids.iter().map(|own| excerpt(own)).collect();
    ids.join(", ")
}

impl Draft {
    pub fn is_over(&self) -> bool {
        self.tokens > self.limit
    }
}

/// Such as `2 entries`.
pub fn entries(number: usize) -> String {
    match number {
        1 => "1 entry".to_owned(),
        _ => format!("{} entries", thousands(number)),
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
