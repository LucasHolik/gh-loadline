//! The `new` command: writes a record with the next free ID.

use std::cell::Cell;
use std::iter;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::check::{self, Report};
use crate::config::{Config, Group, RecordType};
use crate::findings::{Finding, Kind, Severity};
use crate::frontmatter::{self, Content, Document, Field};
use crate::next_id::{self, Mention};
use crate::patterns::{self, Mistake, Patterns};
use crate::records::{Record, Records, SUPERSEDED};
use crate::references;
use crate::repo::{Change, FilePath, ReadError, Repo};
use crate::text::{count, excerpt, is_unsafe, list_at_most, list_in_words, nearest, printable};
use crate::writing::{self, Target, Written};

/// The most characters in a title. Any more belongs in the text.
pub const LONGEST_TITLE: usize = 200;
/// The most bytes of a title in a file name. Some systems allow 255 for all of it.
const LONGEST_SLUG: usize = 60;
/// The file in the folder of a type that has the text for new records.
const TEMPLATE: &str = "_template.md";
/// The most names that a message lists.
const MOST_NAMED: usize = 10;

/// What somebody asked for, as it was typed.
pub struct Request {
    pub record_type: String,
    pub title: String,
    pub paths: Vec<String>,
    pub status: Option<String>,
    pub supersedes: Vec<String>,
}

/// A record to mark as superseded.
struct Old<'r> {
    record: &'r Record,
    contents: Vec<u8>,
    /// Nothing if its status is right already.
    changed: Option<Vec<u8>>,
}

/// Writes the record, and changes the status of those that it supersedes. The error
/// is safe to print, and then nothing was changed unless it says otherwise.
pub fn create(
    repo: &Repo,
    config: &Config,
    records: &Records,
    request: &Request,
) -> Result<Written, String> {
    let own_type = find_type(config, &request.record_type)?;
    let title = clean_title(&request.title)?;
    let status = choose_status(own_type, request)?;
    for pattern in &request.paths {
        check_pattern(repo, pattern)?;
    }
    let mut supersedes: Vec<String> = Vec::new();
    let mut replaced = Vec::new();
    for id in &request.supersedes {
        if !supersedes.contains(id) {
            replaced.push(supersede(repo, config, records, id)?);
            supersedes.push(id.clone());
        }
    }
    let template = find_template(repo, own_type, status)?;

    let next = next_id::find(repo, records, own_type)?;
    let (paths, path_notes) = choose_paths(request, &replaced, &next.id);
    let date = today();
    let mut fields = vec![
        ("id", Content::Text(&next.id)),
        ("title", Content::Text(&title)),
        ("status", Content::Text(status)),
    ];
    fields.extend(date.as_deref().map(|date| ("date", Content::Date(date))));
    fields.push(("paths", Content::List(&paths)));
    fields.push(("supersedes", Content::List(&supersedes)));
    let text = frontmatter::write(&fields, &template.body).map_err(|name| {
        format!(
            "the {name} has something that YAML cannot hold, such as an unusual character. Write \
             it without that. Nothing was changed."
        )
    })?;

    let path = path_for(own_type, &next.id, &title);
    // Two runs at the same moment may each create a file with this ID, but only one of them can
    // change the record that both replace. So that comes first, and the other stops.
    let replace = replaced.iter().filter_map(|old| {
        Some(Change::Replace {
            path: &old.record.file,
            old: &old.contents,
            new: old.changed.as_deref()?,
        })
    });
    let mut changes: Vec<_> = replace.collect();
    changes.push(Change::Create {
        path: &path,
        new: text.as_bytes(),
    });
    let target = Target {
        id: &next.id,
        path: &path,
        old_path: None,
    };
    // An entry of a log looks like a citation of nothing once a record has its prefix.
    let (is_new_error, is_new_warning) = (Cell::new(false), Cell::new(false));
    let is_known = |finding: &Finding| {
        let follows = next.follows.as_ref();
        if !follows.is_some_and(|mention| mention.is_meant_by(finding)) {
            return false;
        }
        match finding.severity() {
            Severity::Error => is_new_error.set(true),
            _ => is_new_warning.set(true),
        }
        finding.kind() == Kind::CitationMissingElsewhere
    };
    let before = check::run(repo, config, records, false);
    let found = writing::write(repo, &before, &[target], &changes, is_known)?;

    let mut notes = template.notes;
    // A new error says enough, and that there is something to do.
    let follows = next.follows.as_ref().filter(|_| !is_new_error.get());
    notes.extend(follows.map(|own| explain_mention(own, &before, is_new_warning.get(), &path)));
    notes.extend(next.notes);
    for old in replaced.iter().filter(|old| old.changed.is_none()) {
        notes.push(format!(
            "note: {} was {SUPERSEDED} already, but no record said that it replaces it. Now {} \
             does.",
            old.record.id, next.id
        ));
    }
    notes.extend(path_notes);
    let hints = explain_unmatched(repo, config, &paths, &path, &found.notes);
    notes.extend(found.notes);
    notes.extend(hints);
    Ok(Written {
        output: path.to_string(),
        notes,
        is_changed: true,
    })
}

/// Explains why the ID of a new record follows a mention.
fn explain_mention(
    mention: &Mention,
    before: &Report,
    is_new_warning: bool,
    path: &FilePath,
) -> String {
    let mut note = mention.explain(before);
    let is_warning = is_new_warning || mention.has(Severity::Warning, before);
    if is_warning && !mention.has(Severity::Error, before) {
        note.push_str(" `loadline check` warns about it all the same.");
    }
    if mention.can_be_code {
        note.push_str(&format!(
            " If it does not mean a record, put backticks around it wherever a Markdown file has \
             it, delete {path} and run this command again."
        ));
    }
    note
}

/// Finds the patterns for a new record: those that were given, or else those of the
/// records that it replaces, which would apply to nothing otherwise.
fn choose_paths(request: &Request, replaced: &[Old], id: &str) -> (Vec<String>, Vec<String>) {
    let mut paths: Vec<String> = Vec::new();
    let mut notes = Vec::new();
    let mut add = |pattern: &String| {
        if !paths.contains(pattern) {
            paths.push(pattern.clone());
        }
    };
    if !request.paths.is_empty() {
        request.paths.iter().for_each(add);
        return (paths, notes);
    }
    let mut from = Vec::new();
    for Old { record, .. } in replaced {
        for pattern in &record.paths {
            match patterns::check(&pattern.text) {
                Ok(()) => {
                    add(&pattern.text);
                    if from.last() != Some(&&record.id) {
                        from.push(&record.id);
                    }
                }
                Err(Mistake { problem, next_step }) => {
                    // Here "it" would seem to be the pattern.
                    let next_step = match next_step.strip_prefix("Remove it.") {
                        Some(rest) => format!("Remove the slash.{rest}"),
                        None => next_step,
                    };
                    notes.push(format!(
                        "warning: {id} does not take over \"{}\" from {}, because it {problem} {}",
                        excerpt(&pattern.text),
                        record.id,
                        printable(&next_step)
                    ));
                }
            }
        }
    }
    if !paths.is_empty() {
        notes.push(format!(
            "note: {id} takes over the `paths` of {}: {}.",
            list_in_words(&from, |id| (*id).clone()),
            list_at_most(MOST_NAMED, &paths, |path| format!("\"{}\"", excerpt(path)))
        ));
    }
    (paths, notes)
}

/// Says which patterns of a new record match nothing, now that it is written, unless
/// `found` does, and what they may have meant.
fn explain_unmatched(
    repo: &Repo,
    config: &Config,
    paths: &[String],
    path: &FilePath,
    found: &[String],
) -> Vec<String> {
    let mut notes = Vec::new();
    for pattern in paths {
        // The record itself is a file too.
        let is_own = Patterns::new([&**pattern]).is_ok_and(|own| !own.matching(path).is_empty());
        if is_own || matches_a_file(repo, pattern) {
            continue;
        }
        let shown = excerpt(pattern);
        let meant = suggest(repo, pattern).map(|meant| format!("\"{}\"", printable(&meant)));
        let meant = meant.filter(|meant| !found.iter().any(|note| note.contains(meant)));
        let hint = meant.map(|meant| format!(" If you meant {meant}, correct it in {path}."));
        // The check explains why, where it looks at records.
        if config.record_limit().is_none() {
            notes.push(format!(
                "warning: no file that Git lists matches \"{shown}\" yet.{}",
                hint.unwrap_or_default()
            ));
        } else if let Some(hint) = hint {
            notes.push(format!("note: \"{shown}\" matches no file.{hint}"));
        }
    }
    notes
}

fn find_type<'c>(config: &'c Config, name: &str) -> Result<&'c RecordType, String> {
    let types = config.record_types();
    if let Some(found) = types.iter().find(|own| own.name == name) {
        return Ok(found);
    }
    let names = types.iter().map(|own| own.name.as_str());
    let meant = nearest(name, names).map(|name| format!(" Did you mean `{name}`?"));
    Err(format!(
        "`{}` is not a type of record.{} The types are {}.",
        excerpt(name),
        meant.unwrap_or_default(),
        list_at_most(MOST_NAMED, types, |own| format!("`{}`", own.name))
    ))
}

/// Makes a title one line without spaces around it, or says why it cannot be used.
fn clean_title(title: &str) -> Result<String, String> {
    let is_break = |letter: char| letter.is_whitespace() && is_unsafe(letter);
    let parts = title.split(is_break).map(str::trim);
    let parts: Vec<_> = parts.filter(|part| !part.is_empty()).collect();
    let title = parts.join(" ");
    if title.is_empty() {
        return Err("the title is empty. Say in one line what the record is about.".to_owned());
    }
    if let Some(letter) = title.chars().find(|&letter| is_unsafe(letter)) {
        return Err(format!(
            "the title has the character {}, which nobody can see, and which could change how \
             other text is shown. Write the title without it.",
            letter.escape_default()
        ));
    }
    let length = title.chars().count();
    if length > LONGEST_TITLE {
        return Err(format!(
            "the title has {}, and the most is {LONGEST_TITLE}. Shorten it, and put the rest in \
             the text of the record.",
            count(length, "character")
        ));
    }
    Ok(title)
}

/// Finds the status for a new record, given that one which supersedes others must
/// apply already.
fn choose_status<'c>(own_type: &'c RecordType, request: &Request) -> Result<&'c str, String> {
    let name = &own_type.name;
    let supersedes = !request.supersedes.is_empty();
    if supersedes && own_type.group_of(SUPERSEDED).is_none() {
        return Err(format!(
            "the type `{name}` has no status `{SUPERSEDED}`, so its records cannot supersede \
             others. Leave out --supersedes, and mention the others in the text."
        ));
    }
    let first = |group| own_type.statuses.iter().find(|&&(own, _)| own == group);
    let (open, active) = (first(Group::Open), first(Group::Active));
    let Some(status) = &request.status else {
        let usual = if supersedes {
            active.or(open)
        } else {
            open.or(active)
        };
        // Every type has a status, but it may be that of a record that is history.
        return match usual.or(own_type.statuses.first()) {
            Some((_, status)) if status != SUPERSEDED => Ok(status),
            _ => Err(format!(
                "the type `{name}` has no status that a new record can have. Add one to `open` or \
                 `active` in loadline.toml."
            )),
        };
    };
    let Some((group, status)) = own_type.statuses.iter().find(|(_, own)| own == status) else {
        return Err(not_a_status(own_type, status));
    };
    if status == SUPERSEDED {
        return Err(format!(
            "a new record cannot be `{SUPERSEDED}`, because nothing replaces it yet. Create it with \
             another status, then create the one that replaces it with --supersedes."
        ));
    }
    if let (true, Some((_, expected))) = (supersedes && *group != Group::Active, active) {
        return Err(format!(
            "a record that supersedes others must apply already, but `{}` is not an active status \
             of the type `{name}`. Leave out --status for `{}`, or leave out --supersedes until \
             it is settled.",
            excerpt(status),
            excerpt(expected)
        ));
    }
    Ok(status)
}

/// Says which statuses a type has, to somebody who asked for another one.
pub fn not_a_status(own_type: &RecordType, status: &str) -> String {
    let known = own_type.statuses.iter().map(|(_, own)| own.as_str());
    let meant = nearest(status, known);
    let meant = meant.map(|meant| format!(" Did you mean `{}`?", excerpt(meant)));
    format!(
        "`{}` is not a status of the type `{}`.{} It has {}.",
        excerpt(status),
        own_type.name,
        meant.unwrap_or_default(),
        list_at_most(MOST_NAMED, &own_type.statuses, |(_, own)| {
            format!("`{}`", excerpt(own))
        })
    )
}

/// Finds a record to supersede, and works out its new contents.
fn supersede<'r>(
    repo: &Repo,
    config: &Config,
    records: &'r Records,
    id: &str,
) -> Result<Old<'r>, String> {
    let shown = excerpt(id);
    let found: Vec<_> = records.with_id(id).collect();
    let unreadable = records.unreadable().iter().chain(records.doubtful());
    let unreadable: Vec<_> = unreadable
        .filter(|own| own.id.as_deref() == Some(id))
        .collect();
    let record = match (&found[..], &unreadable[..]) {
        ([record], []) => *record,
        ([], [only, ..]) => {
            return Err(format!(
                "{shown} cannot be superseded until it can be read. {}",
                only.problem.explain()
            ));
        }
        ([], []) => {
            let mut ids = records.all().iter().map(|own| own.id.as_str());
            let meant = ids.find(|own| is_same_number(own, id));
            let next_step = match meant {
                _ if id.contains([',', ' ']) => "Repeat the option for each one, as in \
                                                 `--supersedes D-001 --supersedes D-002`."
                    .to_owned(),
                Some(meant) => format!("Did you mean {meant}?"),
                None => "Correct the ID after --supersedes.".to_owned(),
            };
            return Err(format!("no record has the ID {shown}. {next_step}"));
        }
        _ => {
            let files = found.iter().map(|own| &own.file);
            let files: Vec<_> = files
                .chain(unreadable.iter().map(|own| &own.file))
                .collect();
            return Err(format!(
                "{} have the ID {shown}, so nobody can tell which one to supersede. Run `loadline \
                 renumber <file>` with the newer one first.",
                list_in_words(&files, |file| file.to_string())
            ));
        }
    };
    let prefix = id.split('-').next().unwrap_or_default();
    let mut types = config.record_types().iter();
    let old_type = types.find(|own| own.prefix == prefix);
    if let Some(old_type) = old_type
        && old_type.group_of(SUPERSEDED).is_none()
    {
        return Err(format!(
            "{shown} cannot be superseded, because the type `{}` has no status `{SUPERSEDED}`. \
             Mention it in the text instead.",
            old_type.name
        ));
    }
    let contents = writing::read(repo, &record.file)?;
    if record.status == SUPERSEDED {
        let all = records.all().iter();
        let newer: Vec<_> = all
            .filter(|own| own.supersedes.iter().any(|old| old == id))
            .collect();
        if !newer.is_empty() {
            return Err(format!(
                "{shown} is {SUPERSEDED} already, by {}. Supersede that instead, or leave out \
                 --supersedes.",
                list_in_words(&newer, |own| own.id.clone())
            ));
        }
        return Ok(Old {
            record,
            contents,
            changed: None,
        });
    }
    let changed = frontmatter::replace_text(&contents, "status", SUPERSEDED).ok_or_else(|| {
        format!(
            "the status in {} cannot be changed without changing anything else. Change it to \
             `{SUPERSEDED}` by hand, then try again.",
            record.file
        )
    })?;
    Ok(Old {
        record,
        contents,
        changed: Some(changed),
    })
}

/// Whether somebody may have meant this ID by another text, such as `d-12` for
/// `D-012`.
fn is_same_number(id: &str, typed: &str) -> bool {
    let (Some((prefix, number)), Some((other, typed))) =
        (id.split_once('-'), typed.split_once('-'))
    else {
        return false;
    };
    prefix.eq_ignore_ascii_case(other)
        && number.trim_start_matches('0') == typed.trim_start_matches('0')
}

/// Refuses a pattern for `paths` that would never match a file as it is written.
fn check_pattern(repo: &Repo, typed: &str) -> Result<(), String> {
    let shown = excerpt(typed);
    if let Err(Mistake { problem, next_step }) = patterns::check(typed) {
        let next_step = match suggest(repo, typed) {
            Some(meant) => format!("Did you mean \"{}\"?", printable(&meant)),
            None => printable(&next_step),
        };
        return Err(format!("\"{shown}\" after --path {problem} {next_step}"));
    }
    if patterns::is_glob(typed) || matches_a_file(repo, typed) {
        return Ok(());
    }
    let Ok(Some(folder)) = repo.locate_folder(typed) else {
        return Ok(());
    };
    let inside = patterns::join(&folder.exact(), "**");
    let next_step = if matches_a_file(repo, &inside) {
        format!("Write \"{}\" for every file in it.", printable(&inside))
    } else {
        "Git lists none in it, perhaps because it ignores them, so name something that Git lists."
            .to_owned()
    };
    Err(format!(
        "\"{shown}\" after --path is a folder, and only files count. {next_step}"
    ))
}

/// Whether a pattern can be used, and matches a file that Git lists.
fn matches_a_file(repo: &Repo, pattern: &str) -> bool {
    let matched = |pattern| references::matched(repo, iter::once(pattern));
    patterns::check(pattern).is_ok() && matched(pattern).is_ok_and(|found| !found.is_empty())
}

/// Finds a pattern that matches something, if a path was typed from the current
/// folder, in full, with backslashes, or as a folder.
fn suggest(repo: &Repo, typed: &str) -> Option<String> {
    let slashed = typed.replace('\\', "/");
    if slashed.trim().is_empty() {
        return None;
    }
    let (start, rest) = patterns::split(&slashed);
    let (start, rest) = match start.strip_suffix('/') {
        // The top of the file system, or a folder typed as such.
        Some(folder) if rest.is_empty() && !folder.is_empty() => (folder, "**"),
        _ => (start, rest),
    };
    let from_here = if start.is_empty() { "." } else { start };
    let asked = repo.find_asked(Path::new(from_here)).ok().flatten();
    let from_here = asked.map(|asked| {
        let rest = if asked.is_folder && rest.is_empty() {
            "**"
        } else {
            rest
        };
        patterns::join(&asked.path.exact(), rest)
    });
    let from_the_top = patterns::join(start.trim_start_matches("./"), rest);
    let candidates = from_here.into_iter().chain([from_the_top]);
    let mut candidates = candidates.filter(|meant| meant != typed);
    candidates.find(|meant| matches_a_file(repo, meant))
}

/// What a new record has below its frontmatter.
struct Template {
    body: String,
    /// What was not used. Each is one line that is safe to print.
    notes: Vec<String>,
}

/// Finds the text for a new record with this status: the template of the type without
/// its own frontmatter, or a line that says what to write.
fn find_template(repo: &Repo, own_type: &RecordType, status: &str) -> Result<Template, String> {
    let path = format!("{}/{TEMPLATE}", own_type.folder);
    let path = FilePath::from_the_top(Path::new(&path));
    let cannot = |reason: &str, next_step: &str| {
        Err(format!(
            "the template {path} cannot be used: {reason}. {next_step}"
        ))
    };
    let mut notes = Vec::new();
    let is_folder = matches!(repo.locate_folder(&own_type.folder), Ok(Some(_)));
    let contents = match repo.read(&path) {
        Ok(contents) => contents,
        // If something is wrong with the folder, writing to it says so.
        Err(error) if matches!(error, ReadError::Missing) || !is_folder => {
            if repo.left_out().contains(&path) {
                notes.push(format!(
                    "warning: {path} was not used, because a sparse checkout left it out."
                ));
            }
            let body = default_body(&own_type.name).to_owned();
            return Ok(Template { body, notes });
        }
        Err(error) => {
            let (reason, next_step) = error.explain();
            return cannot(&reason, next_step);
        }
    };
    let Ok(text) = String::from_utf8(contents) else {
        return cannot("it is not valid UTF-8", "Save it as UTF-8.");
    };
    let body =
        match frontmatter::split(&text) {
            Some(document) if document.body_start().is_none() => {
                return cannot(
                    "its frontmatter never ends",
                    "Add a line `---` after the last field.",
                );
            }
            Some(document) => {
                notes.extend(explain_unused(&document, own_type, status).map(|unused| {
                    format!("note: only the text of {path} is used, and not {unused}")
                }));
                document.body()
            }
            None => text.strip_prefix('\u{feff}').unwrap_or(&text),
        };
    let body = body.to_owned();
    Ok(Template { body, notes })
}

/// Names the fields of a template that say something which a new record with this
/// status lacks, if there are any.
fn explain_unused(document: &Document, own_type: &RecordType, status: &str) -> Option<String> {
    let Ok(fields) = document.fields() else {
        return Some("its frontmatter, which is not valid.".to_owned());
    };
    // One that `new` writes is often there only to show its form.
    let says_more = |Field { name, node, .. }: &Field| match name.as_str() {
        "id" | "title" | "date" => false,
        "status" => node
            .texts()
            .any(|own| own != status && own_type.group_of(own).is_some()),
        "paths" => node.texts().any(|own| {
            let is_example = own.contains(['<', '>']) || !own.contains(char::is_alphanumeric);
            patterns::check(own).is_ok() && !is_example
        }),
        "supersedes" => node
            .texts()
            .any(|own| own.contains(|digit| ('1'..='9').contains(&digit))),
        _ => true,
    };
    let unused: Vec<_> = fields.iter().filter(|own| says_more(own)).collect();
    (!unused.is_empty()).then(|| {
        format!(
            "what its frontmatter says about {}. Add that to the new file if it needs it.",
            list_at_most(MOST_NAMED, &unused, |own| format!(
                "`{}`",
                excerpt(&own.name)
            ))
        )
    })
}

/// Says what to write. In a comment, so that nobody takes it for what was decided.
fn default_body(type_name: &str) -> &'static str {
    match type_name {
        "decision" => "<!-- Why this was chosen, and what was ruled out. -->",
        "bug" => "<!-- How to cause it, what happens, and what should happen instead. -->",
        "edge-case" => "<!-- When it happens, what should happen, and which test covers it. -->",
        _ => "<!-- What someone needs to know before changing the files that this is about. -->",
    }
}

/// The path for a record with this ID and title, which may be empty.
pub fn path_for(own_type: &RecordType, id: &str, title: &str) -> FilePath {
    let slug = slug(title);
    let hyphen = if slug.is_empty() { "" } else { "-" };
    let path = format!("{}/{id}{hyphen}{slug}.md", own_type.folder);
    FilePath::from_the_top(Path::new(&path))
}

/// Turns a title into part of a file name: its letters and digits in lower case,
/// with one hyphen in place of spaces, punctuation and symbols. This has nothing that
/// Windows reserves.
fn slug(title: &str) -> String {
    let mut slug = String::new();
    for letter in title.chars().flat_map(char::to_lowercase) {
        let in_word = !slug.is_empty() && !slug.ends_with('-');
        if letter.is_alphanumeric() || in_word && is_spelling(letter) {
            slug.push(letter);
        } else if in_word && !is_mark(letter) {
            slug.push('-');
        }
    }
    // A digit after the ID would make it part of a longer number, as in `B-737-800`,
    // and then a mention of the file would not cite the record.
    let mut slug = slug.as_str();
    while slug.starts_with(char::is_numeric) {
        slug = slug.split_once('-').map_or("", |(_, rest)| rest);
    }
    if slug.len() > LONGEST_SLUG {
        let mut end = LONGEST_SLUG;
        while !slug.is_char_boundary(end) {
            end -= 1;
        }
        // The last word is cut only if it is most of the name.
        let is_whole = slug[end..].starts_with('-');
        let last = slug[..end].rfind('-').filter(|&last| last > end / 2);
        slug = &slug[..if is_whole { end } else { last.unwrap_or(end) }];
    }
    slug.trim_end_matches('-').to_owned()
}

/// Whether a character only changes the one before it, or cannot be seen, such as a
/// combining accent or a joiner. It never separates words.
fn is_mark(letter: char) -> bool {
    // This escapes just those, apart from quotes, backslashes and white space.
    !letter.is_ascii() && !letter.is_whitespace() && letter.escape_debug().len() > 1
}

/// Whether a mark is needed to spell words in the scripts from Devanagari to Khmer,
/// such as the virama in Hindi and the tone marks of Thai.
///
/// Other marks are left out, and so is the dot below of Hindi and its relatives,
/// because macOS and Git may join them to the letter before, which would change the
/// name. Not every such change is prevented: a vowel sign in two parts, as in Bengali
/// and Tamil, may still be joined or split, and so may a letter that has its dot
/// already, such as U+09DF.
fn is_spelling(letter: char) -> bool {
    const DOTS_BELOW: [char; 6] = [
        '\u{93c}', '\u{9bc}', '\u{a3c}', '\u{abc}', '\u{b3c}', '\u{cbc}',
    ];
    ('\u{900}'..='\u{17ff}').contains(&letter) && is_mark(letter) && !DOTS_BELOW.contains(&letter)
}

/// The date in UTC as `YYYY-MM-DD`, or nothing if the clock is far wrong.
fn today() -> Option<String> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
    let days = u32::try_from(now.as_secs() / 86_400).ok()?;
    let (year, month, day) = date(days);
    (year < 10_000).then(|| format!("{year:04}-{month:02}-{day:02}"))
}

/// The year, month and day that comes this many days after 1970-01-01.
fn date(mut days: u32) -> (u32, u32, u32) {
    let is_leap =
        |year: u32| year.is_multiple_of(4) && !year.is_multiple_of(100) || year.is_multiple_of(400);
    let mut year = 1970;
    loop {
        let length = 365 + u32::from(is_leap(year));
        if days < length || year == 10_000 {
            break;
        }
        days -= length;
        year += 1;
    }
    let february = 28 + u32::from(is_leap(year));
    let mut month = 1;
    for length in [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30] {
        if days < length {
            break;
        }
        days -= length;
        month += 1;
    }
    (year, month, days + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_right_at_the_ends_of_months_and_years() {
        // Each is from `date --utc --date=@$((days * 86400))`.
        for (days, expected) in [
            (0, (1970, 1, 1)),
            (30, (1970, 1, 31)),
            (31, (1970, 2, 1)),
            (59, (1970, 3, 1)),
            (364, (1970, 12, 31)),
            (365, (1971, 1, 1)),
            (789, (1972, 2, 29)),
            (790, (1972, 3, 1)),
            (1095, (1972, 12, 31)),
            (11_016, (2000, 2, 29)),
            (11_017, (2000, 3, 1)),
            (20_811, (2026, 12, 24)),
            (47_540, (2100, 2, 28)),
            (47_541, (2100, 3, 1)),
        ] {
            assert_eq!(date(days), expected, "{days}");
        }
    }

    #[test]
    fn a_slug_has_only_letters_digits_and_single_hyphens() {
        for (title, expected) in [
            ("Keep sessions in cookies", "keep-sessions-in-cookies"),
            ("  Use a: b, (not) c!  ", "use-a-b-not-c"),
            ("../../etc/passwd", "etc-passwd"),
            (r"C:\con.txt", "c-con-txt"),
            ("Zoë déjà", "zoë-déjà"),
            // The same with accents that are characters of their own.
            ("Zoe\u{308}", "zoe"),
            ("İstanbul ẞ", "istanbul-ß"),
            ("日本語 テスト", "日本語-テスト"),
            // Marks that belong to a letter do not end the word.
            ("Cafe\u{301} au lait", "cafe-au-lait"),
            ("हिन्दी में लिखें", "हिन्दी-में-लिखें"),
            ("ज़रूरी, सत्र", "जरूरी-सत्र"),
            ("ที่นี่ น้ำ", "ที่นี่-น้ำ"),
            ("ភាសាខ្មែរ", "ភាសាខ្មែរ"),
            // Neither do characters that nobody sees.
            ("می\u{200c}خواهم بروم", "میخواهم-بروم"),
            ("co\u{ad}operate \u{feff}x", "cooperate-x"),
            // Nothing goes without a letter.
            ("\u{94d} x \u{e48}y", "x-y"),
            ("I ❤\u{fe0f} C\u{20e3}", "i-c"),
            ("a—b…c“d”e।f、g€h", "a-b-c-d-e-f-g-h"),
            ("snake_case", "snake-case"),
            ("🚢", ""),
            ("...", ""),
            // The ID must stay a whole word.
            ("404 on login", "on-login"),
            ("2026-12-24 outage", "outage"),
            ("2024", ""),
            ("½ x", "x"),
        ] {
            assert_eq!(slug(title), expected, "{title:?}");
        }
    }

    #[test]
    fn a_long_slug_is_cut_between_words_or_characters() {
        let long = "word ".repeat(30);
        assert_eq!(slug(&long), format!("word{}", "-word".repeat(11)));
        assert_eq!(slug(&"é".repeat(100)), "é".repeat(30));
        assert_eq!(slug(&"語".repeat(100)), "語".repeat(20));
        assert_eq!(slug(&format!("a {}", "b".repeat(100))).len(), LONGEST_SLUG);
        let exact = format!("{} b", "a".repeat(LONGEST_SLUG));
        assert_eq!(slug(&exact), "a".repeat(LONGEST_SLUG));
    }

    #[test]
    fn a_title_becomes_one_line() {
        assert_eq!(clean_title(" a\r\n\tb\n\n c  d ").unwrap(), "a b c  d");
        for title in ["", " \n\t ", "a\0b", "a\x1b[31m", "a\u{202e}b", "a\u{7f}"] {
            assert!(clean_title(title).is_err(), "{title:?}");
        }
        assert!(clean_title(&"é".repeat(LONGEST_TITLE)).is_ok());
        let error = clean_title(&"é".repeat(LONGEST_TITLE + 1)).unwrap_err();
        assert!(error.contains("201 characters"), "{error}");
    }
}
