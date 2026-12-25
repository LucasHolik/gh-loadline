//! How a record looks wherever a command prints one, as text or JSON.

use crate::json::{Fields, Value};
use crate::records::{Lost, Problem, Record};
use crate::repo::{FilePath, ReadError, Repo};
use crate::text::{count, is_unsafe, printable, thousands};

/// The most characters of a title in a list.
const LONGEST_TITLE: usize = 120;

/// Reads the body of a record, without empty lines around it, and with the same line
/// endings on every platform.
pub fn body(repo: &Repo, record: &Record) -> Result<String, ReadError> {
    let body = record.body(repo)?.replace("\r\n", "\n");
    let body = body.trim_end();
    let blank = body.len() - body.trim_start().len();
    let start = body[..blank].rfind('\n').map_or(0, |end| end + 1);
    Ok(body[start..].to_owned())
}

/// A record as text, with these lines about it, which must be safe to print, and its
/// body.
///
/// Every line of the body is indented, and no other line is. So a record cannot
/// imitate where the next one starts, or anything else that Loadline says.
pub fn whole(record: &Record, about: &[String], body: &str) -> String {
    let mut text = format!("## {}: {}\n", record.id, printable(&record.title));
    text.push_str(&printable(&record.status));
    if let Some(date) = &record.date {
        text.push_str(&format!(", {date}"));
    }
    text.push_str(&format!(", {}", record.file));
    for line in about {
        text.push('\n');
        text.push_str(line);
    }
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

/// One line of a list, with what is needed to find a record and to judge whether to
/// read it.
pub fn line(record: &Record) -> String {
    format!(
        "- {}: {} ({}, {})",
        record.id,
        printable(&short_title(record)),
        printable(&record.status),
        record.file
    )
}

/// The start of a long title. It is not safe to print.
pub fn short_title(record: &Record) -> String {
    let mut characters = record.title.chars();
    let mut start: String = characters.by_ref().take(LONGEST_TITLE).collect();
    if characters.next().is_some() {
        start.push('…');
    }
    start
}

/// The last line of a list that was cut.
pub fn and_more(number: usize) -> String {
    format!("- and {} more", thousands(number))
}

/// What JSON says about a record, whichever command prints it.
pub fn fields(record: &Record, title: String, tokens: Option<usize>) -> Fields {
    let mut fields: Fields = vec![
        ("id", record.id.as_str().into()),
        ("title", Value::Text(title)),
        ("status", record.status.as_str().into()),
        ("group", record.group.key().into()),
    ];
    fields.extend(record.date.as_deref().map(|date| ("date", date.into())));
    fields.push(("path", path(&record.file)));
    fields.extend(tokens.map(|tokens| ("tokens", Value::Number(tokens))));
    fields
}

/// What JSON says about a file that cannot be used as a record.
pub fn unusable(id: Option<&str>, file: &FilePath, problem: &Problem) -> Value {
    let mut fields: Fields = id.map(|id| ("id", id.into())).into_iter().collect();
    fields.push(("path", path(file)));
    fields.extend(problem.line.map(|line| ("line", Value::Number(line))));
    fields.push(("message", problem.message.as_str().into()));
    fields.push(("next_step", problem.next_step.as_str().into()));
    let more = (problem.more > 0).then_some(problem.more);
    fields.extend(more.map(|more| ("more_problems", Value::Number(more))));
    Value::Object(fields)
}

/// What JSON says about where the trail of a superseded record is lost, apart from
/// its ID.
pub fn lost(lost: &Lost) -> Fields {
    let mut fields = Fields::new();
    let clues = lost.clues;
    if !clues.also_by.is_empty() {
        fields.push(("also_replaced_by", Value::List(texts(&clues.also_by))));
    }
    if clues.more > 0 {
        fields.push(("more_replacements", Value::Number(clues.more)));
    }
    if !clues.perhaps_by.is_empty() {
        let files = clues.perhaps_by.iter().map(path);
        fields.push(("perhaps_by", Value::List(files.collect())));
    }
    fields
}

/// A sentence about files that Git may not have listed. Show it, next to that about
/// what a sparse checkout left out, wherever something could be missed.
pub fn explain_git_warnings(repo: &Repo) -> Option<String> {
    let warnings = repo.git_warnings().len();
    (warnings > 0).then(|| {
        format!(
            "Git gave {} when it listed the files, so some may be missing here. `loadline check` \
             has the text.",
            count(warnings, "warning")
        )
    })
}

/// A path as JSON gives it.
pub fn path(file: &FilePath) -> Value {
    file.exact().as_ref().into()
}

/// A list of texts, such as sentences.
pub fn texts(texts: impl IntoIterator<Item = impl AsRef<str>>) -> Vec<Value> {
    texts.into_iter().map(|text| text.as_ref().into()).collect()
}
