//! Writes what applies as text or JSON that is never over a limit, and says what
//! had to be left out.
//!
//! Sizes here are in characters, because those add up and tokens do not.

use std::fmt::Display;

use super::{Applying, Citing, Context};
use crate::json::{self, Fields, Value};
use crate::repo::Repo;
use crate::text::{count, is_unsafe, list_in_words, printable, thousands};
use crate::tokens::CHARACTERS_PER_TOKEN;

/// One group of notes, or the list of records that are not printed, gets this
/// fraction of the room before the records do.
const SHARE: usize = 8;
/// Enough for one ordinary note, however low the limit is.
const LEAST_SHARE: usize = 400;
/// The most characters of a path in the first line, and of a title in a list.
const LONGEST_NAME: usize = 120;
/// More than the headings and counts of all groups of notes in text take.
const HEADINGS: usize = 500;

/// The most entries of a group that text shows, where they are of less and less
/// use. JSON has as many as there is room for.
const MOST_UNREADABLE: usize = 10;
const MOST_MISSING: usize = 5;

/// The first entries of a group, as many as there was room for.
struct Group<T> {
    shown: Vec<T>,
    /// How many are left out.
    more: usize,
    /// The characters that all would take, if there was no limit.
    whole: usize,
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
    fn new(characters: usize) -> Self {
        Self {
            left: characters / 2,
            share: (characters / SHARE).max(LEAST_SHARE),
        }
    }

    /// Takes the first entries that fit, up to a number of them. Each also takes
    /// one character to separate it from the next.
    fn take<T: Display>(&mut self, entries: Vec<T>, most: usize) -> Group<T> {
        let mut group = Group {
            shown: Vec::new(),
            more: entries.len().saturating_sub(most),
            whole: 0,
        };
        let mut room = self.share.min(self.left);
        for entry in entries.into_iter().take(most) {
            let size = size(&entry) + 1;
            group.whole += size;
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
fn fit<'c, 'r, T: Display>(
    records: &'c [Applying<'r>],
    room: usize,
    whole_room: usize,
    frame: usize,
    separator: usize,
    whole: impl Fn(&'c Applying<'r>) -> Option<T>,
    entry: impl Fn(&'c Applying<'r>) -> T,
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

/// The limit in tokens that this many characters need, and a few more to be sure.
fn tokens_for(characters: usize) -> usize {
    const SPARE: usize = 40;
    let tokens = (characters + SPARE).div_ceil(CHARACTERS_PER_TOKEN);
    tokens.next_multiple_of(100)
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
        let short_headline = size(&self.headline(None, limit));
        let headline_size = short_headline
            .max(size(&self.headline(Some(usize::MAX), limit)))
            // Before the first paragraph below it.
            + 2;
        let mut room = Room::new(characters.saturating_sub(headline_size + HEADINGS));

        let mut whole = headline_size;
        let mut before = Vec::new();
        let unreadable = self.unreadable.iter();
        let unreadable = unreadable.map(|own| format!("- {}", own.problem)).collect();
        let unreadable = room.take(unreadable, MOST_UNREADABLE);
        if !self.unreadable.is_empty() {
            let all = count(self.unreadable.len(), "record");
            let heading = format!("{all} cannot be used, but might apply:");
            whole += size(&heading) + unreadable.whole;
            before.push(unreadable.under(heading));
        }
        let gaps = self.gaps.iter().map(|gap| format!("note: {gap}"));
        let gaps = room.take(gaps.collect(), usize::MAX);
        whole += gaps.whole;
        let mut notes = gaps.shown;
        if gaps.more > 0 {
            let more = count(gaps.more, "more note");
            notes.push(format!("note: {more} did not fit in the limit."));
        }
        if !self.missing_paths.is_empty() {
            let are = if self.missing_paths.len() == 1 {
                "does"
            } else {
                "do"
            };
            let note = format!(
                "note: {} {are} not exist, so only the `paths` of records could match.",
                list_in_words(&self.missing_paths, |path| end_of(path))
            );
            whole += size(&note);
            notes.push(note);
        }
        if !notes.is_empty() {
            before.push(notes.join("\n"));
        }

        let mut after = Vec::new();
        let missing = self.missing_records.iter();
        let missing = missing.map(|own| format!("{} ({}:{})", own.id, own.file, own.line));
        let missing = room.take(missing.collect(), MOST_MISSING);
        if !self.missing_records.is_empty() {
            whole += missing.whole;
            let mut names = missing.shown;
            if missing.more > 0 {
                names.push(format!("{} more", thousands(missing.more)));
            }
            after.push(format!(
                "IDs that are cited, but that no record has: {}.",
                names.join(", ")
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

        let notes = before.iter().chain(&after);
        let notes: usize = notes.map(|text| size(text) + 2).sum();
        // The blank line before the list, the line that counts what it leaves out,
        // and the longest heading.
        let frame = 2 + size(&and_more(usize::MAX)) + 1 + size(&self.list_heading(usize::MAX));
        let fit = fit(
            &self.applying,
            characters.saturating_sub(headline_size + notes),
            characters.saturating_sub(short_headline + notes),
            frame,
            2,
            |own| Some(own.to_text(&body(self.repo, own)?)),
            Applying::to_line,
        );

        let is_whole = fit.listed.is_empty() && fit.more == 0;
        let mut paragraphs = vec![self.headline((!is_whole).then_some(fit.printed.len()), limit)];
        paragraphs.extend(before);
        paragraphs.extend(fit.printed);
        if !is_whole {
            let enough = fit.whole.map(|own| tokens_for(own + whole + HEADINGS));
            let list = Group {
                shown: fit.listed,
                more: fit.more,
                whole: 0,
            };
            paragraphs.push(list.under(self.list_heading(enough.unwrap_or(0))));
        }
        paragraphs.extend(after);
        paragraphs.join("\n\n")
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
        if names.is_empty() {
            return format!("No record applies.{compared}");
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
            0 if !self.has_records => {
                return format!(
                    "No record applies to {names}, because this repository has none.{compared}"
                );
            }
            0 if self.retired.is_some_and(|retired| retired > 0) => {
                format!("No open or active record applies to {names}.")
            }
            0 => format!("No record applies to {names}."),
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

    /// Says how to see the records that are only listed. The limit that all of them
    /// need is 0 if it is not known.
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
    pub fn to_json(&self, limit: usize) -> Value {
        // Everything but the entries of the lists.
        let empty = LISTS.map(|name| (name, Vec::new(), usize::MAX));
        let frame = size(&self.document(limit, empty.into(), Some(usize::MAX)));
        let characters = characters_in(limit).saturating_sub(frame);

        let unreadable = self.unreadable.iter().map(|own| {
            let mut fields: Fields = own.id.map(|id| ("id", id.into())).into_iter().collect();
            fields.push(("path", own.file.exact().as_ref().into()));
            fields.push(("problem", own.problem.as_str().into()));
            Value::Object(fields)
        });
        let missing = self.missing_records.iter().map(|own| {
            Value::Object(vec![
                ("id", own.id.as_str().into()),
                ("path", own.file.exact().as_ref().into()),
                ("line", Value::Number(own.line)),
            ])
        });
        let changed = self.changed.iter().flat_map(|changes| &changes.paths);
        let paths = self.named.iter().chain(changed);
        let texts = |texts: &[String]| texts.iter().map(|text| text.as_str().into()).collect();
        let mut room = Room::new(characters);
        // In the order of `LISTS`. What matters most takes its room first.
        let mut take = |entries| room.take(entries, usize::MAX);
        let unreadable = take(unreadable.collect());
        let gaps = take(texts(&self.gaps));
        let missing_paths = take(texts(&self.missing_paths));
        let paths = take(paths.map(|path| path.as_str().into()).collect());
        let missing_records = take(missing.collect());
        let notes = [paths, unreadable, gaps, missing_paths, missing_records];

        let whole: usize = notes.iter().map(|group| group.whole).sum();
        let entries = notes.iter().flat_map(|group| &group.shown);
        let used: usize = entries.map(|entry| size(entry) + 1).sum();
        // Without a list, fewer counts are needed.
        let mut lacking = notes.iter().map(|group| group.more).chain([0, 0]);
        let empty = LISTS.map(|name| (name, Vec::new(), lacking.next().unwrap_or(0)));
        let whole_frame = size(&self.document(limit, empty.into(), None));
        let fit = fit(
            &self.applying,
            characters.saturating_sub(used),
            characters_in(limit).saturating_sub(whole_frame + used),
            0,
            1,
            |own| Some(own.to_json(Some(body(self.repo, own)?))),
            |own| own.to_json(None),
        );
        let is_whole = fit.listed.is_empty() && fit.more == 0;
        let enough = fit.whole.filter(|_| !is_whole);
        let enough = enough.map(|own| tokens_for(frame + whole + own));

        let notes = notes.into_iter().map(|group| (group.shown, group.more));
        let lists = notes.chain([(fit.printed, 0), (fit.listed, fit.more)]);
        let lists = LISTS.into_iter().zip(lists);
        let lists = lists.map(|(name, (entries, more))| (name, entries, more));
        self.document(limit, lists.collect(), enough)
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
const LISTS: [&str; 7] = [
    "paths",
    "unreadable",
    "gaps",
    "missing_paths",
    "missing_records",
    "records",
    "left_out",
];

impl Group<String> {
    /// Puts the entries on lines of their own below a heading.
    fn under(self, heading: String) -> String {
        let mut lines = vec![heading];
        lines.extend(self.shown);
        lines.extend((self.more > 0).then(|| and_more(self.more)));
        lines.join("\n")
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
        let mut fields: Fields = vec![
            ("kind", "citation".into()),
            ("path", self.file.exact().as_ref().into()),
            ("line", Value::Number(self.line)),
        ];
        let replaced = self.replaced.as_deref();
        fields.extend(replaced.map(|id| ("replaced_id", id.into())));
        Value::Object(fields)
    }
}
