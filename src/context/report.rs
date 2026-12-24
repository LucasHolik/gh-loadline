//! Writes what applies as text or JSON that is never over a limit, and says what
//! had to be left out.
//!
//! Sizes here are in characters, because those add up and tokens do not.

use std::fmt::Display;

use super::{Applying, Citing, Context, Unreplaced};
use crate::json::{self, Fields, Value};
use crate::repo::Repo;
use crate::text::{count, excerpt, is_unsafe, list_in_words, printable, thousands};
use crate::tokens::CHARACTERS_PER_TOKEN;

/// One group of notes, or the list of records that are not printed, gets this
/// fraction of the room before the records do.
const SHARE: usize = 8;
/// Enough for one ordinary note, however low the limit is.
const LEAST_SHARE: usize = 400;
/// The most characters of a path in the first line, and of a title in a list.
const LONGEST_NAME: usize = 120;
/// More than the headings and counts of all groups of notes in text take, with those
/// of the list of records.
const HEADINGS: usize = 500;

/// The most entries of a group that text shows, where they are of less and less
/// use. JSON has as many as there is room for.
const MOST_UNREADABLE: usize = 10;
const MOST_MISSING: usize = 5;
const MOST_UNREPLACED: usize = 5;

/// The first entries of a group, as many as there was room for.
struct Group<T> {
    shown: Vec<T>,
    /// How many are left out.
    more: usize,
}

/// The paragraphs of text around the records.
struct Notes {
    before: Vec<String>,
    after: Vec<String>,
    /// The characters in them, with the blank line that each needs.
    size: usize,
}

/// The room that is left for notes.
struct Room {
    left: usize,
    share: usize,
}

/// Which records are printed whole, and which are only listed.
struct Fit<T> {
    printed: Vec<T>,
    listed: Vec<T>,
    /// How many are neither.
    more: usize,
    /// The characters that all of them would take, if every one could be read.
    whole: Option<usize>,
}

impl Room {
    /// Shares out half of these characters, or fewer if something else takes most of
    /// them.
    fn new(characters: usize, taken: usize) -> Self {
        let left = (characters / 2).min(characters.saturating_sub(taken));
        let share = (characters / SHARE).max(LEAST_SHARE);
        Self {
            left,
            // However little there is, some is for the next group.
            share: share.min(left - left / 4),
        }
    }

    /// Takes the first entries that fit, up to a number of them. Each also takes
    /// one character to separate it from the next.
    fn take<T: Display>(&mut self, entries: Vec<T>, most: usize) -> Group<T> {
        let mut group = Group {
            shown: Vec::new(),
            more: entries.len().saturating_sub(most),
        };
        let mut room = self.share.min(self.left);
        for entry in entries.into_iter().take(most) {
            let size = size(&entry) + 1;
            if size <= room {
                room -= size;
                self.left -= size;
                group.shown.push(entry);
            } else {
                group.more += 1;
            }
        }
        group
    }
}

fn size(value: &impl Display) -> usize {
    value.to_string().chars().count()
}

/// Chooses the records to print, best first. One that does not fit leaves room for
/// those after it that do.
///
/// `frame` is what the list takes without its entries. An entry takes one more
/// character than it has, and a whole record `separator` more. Without a list, there
/// is `whole_room` instead of `room`.
fn fit<'c, R, T: Display>(
    records: &'c [R],
    room: usize,
    whole_room: usize,
    frame: usize,
    separator: usize,
    whole: impl Fn(&'c R) -> Option<T>,
    entry: impl Fn(&'c R) -> T,
) -> Fit<T> {
    // Thousands of long records could fill the memory, so no more texts are kept than
    // there is room for.
    let mut kept = 0;
    let mut texts = Vec::new();
    let mut sizes = Vec::new();
    for own in records {
        let text = whole(own);
        let size = text.as_ref().map(|text| size(text) + separator);
        texts.push(text.filter(|_| kept + size.unwrap_or(0) <= whole_room));
        kept += size
            .filter(|_| texts.last().is_some_and(Option::is_some))
            .unwrap_or(0);
        sizes.push(size);
    }
    let all: Option<usize> = sizes.iter().copied().sum();
    let has_room = all.is_some_and(|all| all <= whole_room);

    let mut listed: usize = 0;
    if !has_room {
        listed = records.iter().map(|own| size(&entry(own)) + 1).sum();
    }
    let reserve = |index| match index {
        _ if has_room => 0,
        // The list must not take the place of the best one.
        0 => frame,
        _ => frame + listed.min(room / SHARE),
    };
    let mut fit = Fit {
        printed: Vec::new(),
        listed: Vec::new(),
        more: 0,
        whole: all,
    };
    let room = if has_room { whole_room } else { room };
    let mut used = 0;
    let mut others = Vec::new();
    for (index, (own, text)) in records.iter().zip(texts).enumerate() {
        let expected = sizes[index].filter(|size| used + size + reserve(index) <= room);
        // The file may have changed since it was measured.
        let text = expected.and_then(|_| text.or_else(|| whole(own)));
        match text.filter(|text| Some(size(text) + separator) == expected) {
            Some(text) => {
                used += expected.unwrap_or_default();
                fit.printed.push(text);
            }
            None => others.push(own),
        }
    }
    used += frame;
    for own in others {
        let entry = entry(own);
        let size = size(&entry) + 1;
        if used + size <= room {
            used += size;
            fit.listed.push(entry);
        } else {
            fit.more += 1;
        }
    }
    fit
}

/// Finds the limit in tokens to advise, above one that is too low: the lowest
/// multiple of 100 with room for these characters of records, for everything else,
/// and for a little more, because a record may grow before the next call.
///
/// `others` gives what everything else takes within a limit. Notes get more room in
/// a higher one, so this looks again until all of it fits.
fn enough_for(records: usize, limit: usize, others: impl Fn(usize) -> usize) -> usize {
    const SPARE: usize = 500;
    let mut enough = limit;
    loop {
        let characters = records + others(enough) + SPARE;
        if characters <= characters_in(enough) {
            return enough;
        }
        // With the last new line.
        let tokens = (characters + 1).div_ceil(CHARACTERS_PER_TOKEN);
        enough = tokens.max(enough + 1).next_multiple_of(100);
    }
}

/// The most characters in this many tokens, with the last new line.
fn characters_in(limit: usize) -> usize {
    limit.saturating_mul(CHARACTERS_PER_TOKEN) - 1
}

/// The end of a long text, which says the most in a path. It is safe to print.
fn end_of(path: &str) -> String {
    let path = printable(path);
    let length = path.chars().count();
    if length <= LONGEST_NAME {
        return path;
    }
    let end = path.chars().skip(length - LONGEST_NAME);
    format!("…{}", end.collect::<String>())
}

/// The start of a long text.
fn start_of(text: &str) -> String {
    let mut characters = text.chars();
    let mut start: String = characters.by_ref().take(LONGEST_NAME).collect();
    if characters.next().is_some() {
        start.push('…');
    }
    start
}

/// The text of a record without empty lines around it, and with the same line
/// endings on every platform. Nothing if its file cannot be read any more.
fn body(repo: &Repo, own: &Applying) -> Option<String> {
    let body = own.record.body(repo).ok()?.replace("\r\n", "\n");
    let body = body.trim_end();
    let blank = body.len() - body.trim_start().len();
    let start = body[..blank].rfind('\n').map_or(0, |end| end + 1);
    Some(body[start..].to_owned())
}

impl Context<'_> {
    /// Writes everything as text. With the new line that ends it, it is never over
    /// the limit, which is at least `LOWEST_LIMIT` tokens.
    ///
    /// Every line of a record's own text is indented, and no other line is. So a
    /// record cannot imitate where the next one starts.
    pub fn to_text(&self, limit: usize) -> String {
        let characters = characters_in(limit);
        let headline_size = self.headline_size(limit);
        let notes = self.notes(limit);
        // The blank line before the list, the line that counts what it leaves out,
        // and the longest heading.
        let frame = 2 + size(&and_more(usize::MAX)) + 1 + size(&self.list_heading(usize::MAX));
        let short = |limit| size(&self.headline(None, limit));
        let fit = fit(
            &self.applying,
            characters.saturating_sub(headline_size + notes.size),
            characters.saturating_sub(short(limit) + notes.size),
            frame,
            2,
            |own| Some(own.to_text(&body(self.repo, own)?)),
            Applying::to_line,
        );

        let is_whole = fit.listed.is_empty() && fit.more == 0;
        let mut paragraphs = vec![self.headline((!is_whole).then_some(fit.printed.len()), limit)];
        paragraphs.extend(notes.before);
        paragraphs.extend(fit.printed);
        if !is_whole {
            let others = |limit| short(limit) + self.notes(limit).size;
            let enough = fit.whole.map(|own| enough_for(own, limit, others));
            let list = Group {
                shown: fit.listed,
                more: fit.more,
            };
            paragraphs.push(list.under(self.list_heading(enough.unwrap_or(0))));
        }
        paragraphs.extend(notes.after);
        paragraphs.join("\n\n")
    }

    /// The characters that the first line takes at most, with a blank line below it.
    fn headline_size(&self, limit: usize) -> usize {
        let short = size(&self.headline(None, limit));
        short.max(size(&self.headline(Some(usize::MAX), limit))) + 2
    }

    /// Writes as many notes as get room within a limit.
    fn notes(&self, limit: usize) -> Notes {
        let mut missing_paths = String::new();
        if !self.missing_paths.is_empty() {
            let are = if self.missing_paths.len() == 1 {
                "does"
            } else {
                "do"
            };
            missing_paths = format!(
                "note: {} {are} not exist, so only the `paths` of records could match.",
                list_in_words(&self.missing_paths, |path| end_of(path))
            );
        }
        let characters = characters_in(limit);
        let mut room = Room::new(
            characters.saturating_sub(self.headline_size(limit) + HEADINGS),
            size(&missing_paths),
        );

        let mut before = Vec::new();
        let unreadable = self.unreadable.iter();
        let unreadable = unreadable.map(|own| format!("- {}", own.problem.explain()));
        let unreadable = room.take(unreadable.collect(), MOST_UNREADABLE);
        if !self.unreadable.is_empty() {
            let all = count(self.unreadable.len(), "record");
            before.push(unreadable.under(format!("{all} cannot be used, but might apply:")));
        }
        let gaps = self.gaps.iter().map(|gap| format!("note: {gap}"));
        let gaps = room.take(gaps.collect(), usize::MAX);
        let mut notes = gaps.shown;
        if gaps.more > 0 {
            let more = count(gaps.more, "more note");
            notes.push(format!("note: {more} did not fit in the limit."));
        }
        if !missing_paths.is_empty() {
            notes.push(missing_paths);
        }
        if !notes.is_empty() {
            before.push(notes.join("\n"));
        }

        let mut after = Vec::new();
        let missing = self.missing_records.iter();
        let missing = missing.map(|own| format!("{} ({}:{})", own.id, own.file, own.line));
        let missing = room.take(missing.collect(), MOST_MISSING);
        if !self.missing_records.is_empty() {
            after.push(format!(
                "IDs that are cited, but that no {} has: {}.",
                self.a_record(),
                missing.in_words()
            ));
        }
        let unreplaced = self.unreplaced.iter().map(Unreplaced::to_text);
        let unreplaced = room.take(unreplaced.collect(), MOST_UNREPLACED);
        if !self.unreplaced.is_empty() {
            after.push(format!(
                "Superseded by a record that is not known: {}.",
                unreplaced.in_words()
            ));
        }
        if let Some(retired @ 1..) = self.retired {
            let (apply, them) = if retired == 1 {
                ("applies", "it")
            } else {
                ("apply", "them")
            };
            after.push(format!(
                "{} {apply} too. `--all` includes {them}.",
                count(retired, "retired record")
            ));
        }
        let all = before.iter().chain(&after);
        Notes {
            size: all.map(|text| size(text) + 2).sum(),
            before,
            after,
        }
    }

    /// Completes "no", without a claim about records that a sparse checkout left out.
    fn a_record(&self) -> &'static str {
        if self.lacks_records {
            "record here"
        } else {
            "record"
        }
    }

    /// Says how many records apply to what. `printed` is the number of those that
    /// fit, unless all did.
    fn headline(&self, printed: Option<usize>, limit: usize) -> String {
        let named = self.named.iter().map(|name| match name.as_str() {
            "./" => "the whole repository".to_owned(),
            name => end_of(name),
        });
        let mut names: Vec<_> = named.collect();
        let mut compared = String::new();
        if let Some(changes) = &self.changed {
            let with = end_of(&changes.compared_with);
            if changes.paths.is_empty() {
                compared = format!(" Nothing has changed, compared with {with}.");
            } else {
                names.push(count(changes.paths.len(), "changed file"));
                compared = format!(" Changed means compared with {with}.");
            }
        }
        let because = self.no_records_in.map_or(String::new(), |folders| {
            let folders = list_in_words(folders, |folder| excerpt(folder));
            format!(", because Loadline found none in {folders}")
        });
        if names.is_empty() {
            return format!("No {} applies{because}.{compared}", self.a_record());
        }
        let names = if names.len() > 1 && self.changed.is_some() {
            // The changed files must not be among those that are only counted.
            let changed = names.pop().unwrap_or_default();
            format!("{} and {changed}", list_in_words(&names, String::clone))
        } else {
            list_in_words(&names, String::clone)
        };
        let all = self.applying.len();
        let start = match all {
            0 if self.retired.is_some_and(|retired| retired > 0) => {
                format!("No open or active {} applies to {names}.", self.a_record())
            }
            0 => format!("No {} applies to {names}{because}.", self.a_record()),
            1 => format!("1 record applies to {names}."),
            _ => format!("{} records apply to {names}.", thousands(all)),
        };
        let printed = printed.map_or(String::new(), |printed| {
            let limit = thousands(limit);
            match printed.min(all) {
                0 if all == 1 => format!(" Its text does not fit in the limit of {limit} tokens."),
                0 => format!(" The text of none fits in the limit of {limit} tokens."),
                printed => format!(
                    " {} printed whole, and the rest listed at the end, to stay within {limit} \
                     tokens.",
                    thousands(printed)
                ),
            }
        });
        format!("{start}{printed}{compared}")
    }

    /// Says how to see the records that are only listed. The limit at which all of them
    /// are printed is 0 if it is not known.
    fn list_heading(&self, enough: usize) -> String {
        let fewer = if self.is_broad {
            " ask about fewer files,"
        } else {
            ""
        };
        let raise = if enough == 0 {
            "raise `--limit`".to_owned()
        } else {
            format!("use `--limit {enough}` to print all")
        };
        format!("Not printed. Read the files that matter,{fewer} or {raise}:")
    }

    /// Writes everything as one JSON object, within the limit in the same way.
    ///
    /// If a record is left out, `limit_for_all` is a limit at which every record that
    /// applies is printed whole, as long as nothing changes. Lists of notes may still
    /// be cut there. It is missing if a record cannot be read any more.
    pub fn to_json(&self, limit: usize) -> Value {
        let characters = characters_in(limit);
        // Without a record left out, fewer counts are needed.
        let room = characters.saturating_sub(self.empty_size(limit));
        let (notes, others) = self.notes_in_json(limit);
        let used: usize = notes.iter().map(Group::size).sum();
        let fit = fit(
            &self.applying,
            room.saturating_sub(used),
            characters.saturating_sub(others),
            0,
            1,
            |own| Some(own.to_json(Some(body(self.repo, own)?))),
            |own| own.to_json(None),
        );
        let is_whole = fit.listed.is_empty() && fit.more == 0;
        let enough = fit.whole.filter(|_| !is_whole);
        let enough = enough.map(|own| enough_for(own, limit, |limit| self.notes_in_json(limit).1));

        let notes = notes.into_iter().map(|group| (group.shown, group.more));
        let lists = notes.chain([(fit.printed, 0), (fit.listed, fit.more)]);
        let lists = LISTS.into_iter().zip(lists);
        let lists = lists.map(|(name, (entries, more))| (name, entries, more));
        self.document(limit, lists.collect(), enough)
    }

    /// The characters of the JSON without any entries, at most.
    fn empty_size(&self, limit: usize) -> usize {
        let empty = LISTS.map(|name| (name, Vec::new(), usize::MAX));
        size(&self.document(limit, empty.into(), Some(usize::MAX)))
    }

    /// As many notes as get room within a limit, in the order of `LISTS`, and the
    /// characters that everything takes but the records, if none is left out.
    fn notes_in_json(&self, limit: usize) -> ([Group<Value>; 8], usize) {
        let characters = characters_in(limit).saturating_sub(self.empty_size(limit));
        let mut room = Room::new(characters, 0);
        let mut take = |entries| room.take(entries, usize::MAX);
        let texts = |texts: &[String]| texts.iter().map(|text| text.as_str().into()).collect();
        // What matters most takes its room first.
        let unreadable = self.unreadable.iter().map(|own| {
            let mut fields: Fields = own.id.map(|id| ("id", id.into())).into_iter().collect();
            fields.push(("path", own.file.exact().as_ref().into()));
            let problem = &own.problem;
            fields.extend(problem.line.map(|line| ("line", Value::Number(line))));
            fields.push(("message", problem.message.as_str().into()));
            fields.push(("next_step", problem.next_step.as_str().into()));
            let more = (problem.more > 0).then_some(problem.more);
            fields.extend(more.map(|more| ("more_problems", Value::Number(more))));
            Value::Object(fields)
        });
        let unreadable = take(unreadable.collect());
        let gaps = take(texts(&self.gaps));
        let missing = self.missing_records.iter().map(|own| {
            Value::Object(vec![
                ("id", own.id.as_str().into()),
                ("path", own.file.exact().as_ref().into()),
                ("line", Value::Number(own.line)),
            ])
        });
        let missing_records = take(missing.collect());
        let unreplaced = self.unreplaced.iter().map(Unreplaced::to_json);
        let unreplaced_records = take(unreplaced.collect());
        let missing_paths = take(texts(&self.missing_paths));
        let changed = self.changed.as_ref().map(|changes| &*changes.paths);
        let changed_paths = take(texts(changed.unwrap_or_default()));
        let paths = take(texts(&self.named));
        let no_records_in = take(texts(self.no_records_in.unwrap_or_default()));
        let notes = [
            paths,
            changed_paths,
            unreadable,
            gaps,
            missing_paths,
            missing_records,
            unreplaced_records,
            no_records_in,
        ];

        let mut lacking = notes.iter().map(|group| group.more).chain([0, 0]);
        let empty = LISTS.map(|name| (name, Vec::new(), lacking.next().unwrap_or(0)));
        let frame = size(&self.document(limit, empty.into(), None));
        let used: usize = notes.iter().map(Group::size).sum();
        (notes, frame + used)
    }

    /// Takes the name of each list, its entries, and how many it lacks.
    fn document(
        &self,
        limit: usize,
        lists: Vec<(&'static str, Vec<Value>, usize)>,
        enough: Option<usize>,
    ) -> Value {
        let mut fields = Vec::new();
        if let Some(changes) = &self.changed {
            fields.push((
                "compared_with",
                end_of(&changes.compared_with).as_str().into(),
            ));
        }
        let mut cut = Vec::new();
        for (name, entries, more) in lists {
            let applies = match name {
                CHANGED => self.changed.is_some(),
                SEARCHED => self.no_records_in.is_some(),
                _ => true,
            };
            if !applies {
                continue;
            }
            fields.push((name, Value::List(entries)));
            cut.extend((more > 0).then_some((name, Value::Number(more))));
        }
        fields.push(("cut", Value::Object(cut)));
        fields.push(("limit", Value::Number(limit)));
        fields.extend(enough.map(|tokens| ("limit_for_all", Value::Number(tokens))));
        let retired = self.retired.map(Value::Number);
        fields.extend(retired.map(|number| ("retired_left_out", number)));
        json::document("passed", fields)
    }
}

/// The lists in the JSON, in this order.
const LISTS: [&str; 10] = [
    "paths",
    CHANGED,
    "unreadable",
    "gaps",
    "missing_paths",
    "missing_records",
    "unreplaced_records",
    SEARCHED,
    "records",
    "left_out",
];
/// Only there if somebody asked for changed files.
const CHANGED: &str = "changed_paths";
/// Only there if the repository has no record at all.
const SEARCHED: &str = "no_records_in";

impl<T: Display> Group<T> {
    /// The characters in its entries, each with one that separates it from the next.
    fn size(&self) -> usize {
        self.shown.iter().map(|entry| size(entry) + 1).sum()
    }
}

impl Group<String> {
    /// Puts the entries on lines of their own below a heading.
    fn under(self, heading: String) -> String {
        let mut lines = vec![heading];
        lines.extend(self.shown);
        lines.extend((self.more > 0).then(|| and_more(self.more)));
        lines.join("\n")
    }

    /// Puts the entries in one sentence.
    fn in_words(self) -> String {
        let more = (self.more > 0).then(|| format!("{} more", thousands(self.more)));
        let entries: Vec<_> = self.shown.into_iter().chain(more).collect();
        entries.join(", ")
    }
}

impl Unreplaced<'_> {
    fn to_text(&self) -> String {
        let mut place = format!("{}:{}", self.citing.file, self.citing.line);
        if let Some(old) = &self.citing.replaced {
            place.push_str(&format!(" cites {old}, which this replaced"));
        }
        if !self.perhaps_by.is_empty() {
            let files = list_in_words(self.perhaps_by, ToString::to_string);
            place.push_str(&format!(", perhaps by {files}"));
        }
        format!("{} ({place})", self.id)
    }

    fn to_json(&self) -> Value {
        let mut fields: Fields = vec![("id", self.id.into())];
        fields.extend(self.citing.place());
        if !self.perhaps_by.is_empty() {
            let files = self
                .perhaps_by
                .iter()
                .map(|file| file.exact().as_ref().into());
            fields.push(("perhaps_by", Value::List(files.collect())));
        }
        Value::Object(fields)
    }
}

fn and_more(number: usize) -> String {
    format!("- and {} more", thousands(number))
}

impl Applying<'_> {
    /// The record whole, with this body.
    fn to_text(&self, body: &str) -> String {
        let record = self.record;
        let mut text = format!("## {}: {}\n", record.id, printable(&record.title));
        text.push_str(&printable(&record.status));
        if let Some(date) = &record.date {
            text.push_str(&format!(", {date}"));
        }
        text.push_str(&format!(", {}\nWhy: {}", record.file, self.why()));
        if !body.is_empty() {
            text.push('\n');
        }
        for line in body.lines() {
            text.push('\n');
            // Other white space is escaped, so it must be indented too.
            let line = line.trim_end_matches([' ', '\t']);
            if !line.is_empty() {
                text.push_str("  ");
            }
            for letter in line.chars() {
                if letter != '\t' && is_unsafe(letter) {
                    text.extend(letter.escape_default());
                } else {
                    text.push(letter);
                }
            }
        }
        text
    }

    /// Only what is needed to find the record and to judge whether to read it.
    fn to_line(&self) -> String {
        let record = self.record;
        format!(
            "- {}: {} ({}, {})",
            record.id,
            printable(&start_of(&record.title)),
            printable(&record.status),
            record.file
        )
    }

    fn why(&self) -> String {
        let citations = self.citations.iter().map(Citing::to_text);
        let patterns = self.patterns.iter();
        let patterns = patterns.map(|(_, text)| format!("matches {}", printable(text)));
        let mut reasons: Vec<_> = citations
            .chain(patterns)
            .take(super::MOST_REASONS)
            .collect();
        let more = self.reasons() - reasons.len();
        if more > 0 {
            reasons.push(count(more, "more reason"));
        }
        reasons.join("; ")
    }

    fn to_json(&self, body: Option<String>) -> Value {
        let record = self.record;
        let title = if body.is_some() {
            record.title.clone()
        } else {
            start_of(&record.title)
        };
        let mut fields: Fields = vec![
            ("id", record.id.as_str().into()),
            ("title", Value::Text(title)),
            ("status", record.status.as_str().into()),
            ("group", record.group.key().into()),
        ];
        fields.extend(record.date.as_deref().map(|date| ("date", date.into())));
        fields.push(("path", record.file.exact().as_ref().into()));
        fields.extend(self.tokens.map(|tokens| ("tokens", Value::Number(tokens))));
        let patterns = self.patterns.iter().map(|&(_, text)| {
            Value::Object(vec![("kind", "pattern".into()), ("pattern", text.into())])
        });
        let reasons = self.citations.iter().map(Citing::to_json).chain(patterns);
        let reasons: Vec<_> = reasons.take(super::MOST_REASONS).collect();
        let more = self.reasons() - reasons.len();
        fields.push(("reasons", Value::List(reasons)));
        fields.extend((more > 0).then_some(("more_reasons", Value::Number(more))));
        fields.extend(body.map(|body| ("body", Value::Text(body))));
        Value::Object(fields)
    }
}

impl Citing {
    fn to_text(&self) -> String {
        let place = format!("{}:{}", self.file, self.line);
        match &self.replaced {
            Some(old) => format!("{place} cites {old}, which this replaced"),
            None => format!("cited at {place}"),
        }
    }

    fn to_json(&self) -> Value {
        let mut fields: Fields = vec![("kind", "citation".into())];
        fields.extend(self.place());
        Value::Object(fields)
    }

    fn place(&self) -> Fields {
        let mut fields: Fields = vec![
            ("path", self.file.exact().as_ref().into()),
            ("line", Value::Number(self.line)),
        ];
        let replaced = self.replaced.as_deref();
        fields.extend(replaced.map(|id| ("replaced_id", id.into())));
        fields
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::fmt;

    use super::*;

    /// A text that is counted for as long as it is in memory.
    struct Counted<'a> {
        length: usize,
        /// The characters now in memory, and the most there have been.
        kept: &'a Cell<(usize, usize)>,
    }

    impl<'a> Counted<'a> {
        fn new(length: usize, kept: &'a Cell<(usize, usize)>) -> Self {
            let (now, most) = kept.get();
            kept.set((now + length, most.max(now + length)));
            Self { length, kept }
        }
    }

    impl Drop for Counted<'_> {
        fn drop(&mut self) {
            let (now, most) = self.kept.get();
            self.kept.set((now - self.length, most));
        }
    }

    impl Display for Counted<'_> {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(&"x".repeat(self.length))
        }
    }

    /// What must be said anyway may leave less than half for the notes, and then no
    /// group may take all of that either.
    #[test]
    fn notes_get_only_what_is_free() {
        let mut room = Room::new(1_000, 900);
        for expected in [2, 1, 0] {
            let group = room.take(vec!["x".repeat(30); 10], 9);
            assert_eq!((group.shown.len(), group.more), (expected, 10 - expected));
        }
    }

    /// Thousands of long records would fill the memory otherwise.
    #[test]
    fn no_more_texts_are_kept_than_there_is_room_for() {
        let kept = Cell::new((0, 0));
        let mut records = [100; 1_000];
        // It is not kept, but it still counts and is read again.
        records[999] = 10;
        let entry = |_: &usize| Counted::new(1, &kept);
        let whole = |&length: &usize| Some(Counted::new(length, &kept));
        let found = fit(&records, 550, 550, 0, 0, whole, entry);
        let printed: Vec<_> = found.printed.iter().map(|text| text.length).collect();
        assert_eq!(printed, [100, 100, 100, 100, 10]);
        assert_eq!(found.whole, Some(99_910));
        let (_, most) = kept.get();
        // One more is in memory while it is measured.
        assert!(most <= 550 + 100, "{most}");
    }
}
