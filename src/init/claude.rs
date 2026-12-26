//! Sees to it that Claude Code reads the block in AGENTS.md. It reads that file by itself
//! only from version 2.1.277 on, and only where there is no CLAUDE.md of any kind.

use std::fmt::Write;
use std::path::Path;

use super::{AGENTS_FILE, NewFile, Notes, at_the_top, is_listed, name_real, sizes};
use crate::config::{BASELINE_FILE, line_for};
use crate::imports::Imports;
use crate::measure::Measured;
use crate::repo::{FilePath, ReadError, Repo};
use crate::text::{count, list_in_words};

pub const FILE: &str = "CLAUDE.md";
/// The other place where Claude Code looks for the instructions of a project.
const FILE_IN_FOLDER: &str = ".claude/CLAUDE.md";
/// What one person adds to them, usually ignored by Git. It stops Claude Code from reading
/// AGENTS.md too, but only for whoever has it.
const PERSONAL_FILE: &str = "CLAUDE.local.md";

/// One of the files that Claude Code reads at the top of a repository.
struct Own {
    name: &'static str,
    /// Where it is after symlinks, or why it cannot be read.
    real: Result<FilePath, ReadError>,
}

/// Creates CLAUDE.md with an import of AGENTS.md, if Claude Code has no instructions of its
/// own here. That works in every version.
pub fn create(repo: &Repo, notes: &mut Notes) -> Option<NewFile> {
    let is_missing = matches!(repo.locate(FILE), Err(ReadError::Missing));
    // One that Git ignores belongs to one person.
    if !is_missing || is_listed(repo, &at_the_top(FILE_IN_FOLDER)) {
        return None;
    }
    // Next to a CLAUDE.md at the top, it would stop reading these.
    if let Some(other) = find_other_agents_file(repo) {
        // Only the first run has something to say about it.
        if !notes.done.is_empty() {
            notes.done.push(format!(
                "{FILE}: not created, because with one Claude Code would no longer read {other}. \
                 Without one, version 2.1.277 and later read every {AGENTS_FILE}, except for people \
                 with a {PERSONAL_FILE} of their own"
            ));
        }
        return None;
    }
    let line = import_from(&at_the_top(FILE));
    notes.done.push(format!(
        "{FILE}: created, with the line `{line}`, so that Claude Code loads {AGENTS_FILE} in every \
         version"
    ));
    Some(NewFile::create(FILE, format!("{line}\n")))
}

/// Says what to do if Claude Code does not read the block, given the repository with all
/// that this run writes.
pub fn explain(repo: &Repo, notes: &mut Notes) -> Result<(), String> {
    let Some((own, is_personal)) = find_in_the_way(repo) else {
        return Ok(());
    };
    let name = own.name;
    let real = match &own.real {
        Ok(real) => real,
        Err(error) => {
            let (reason, next_step) = error.explain();
            notes.steps.push(format!(
                "{name} cannot be read: {reason}. So Claude Code may not see the block in \
                 {AGENTS_FILE}. {next_step}"
            ));
            return Ok(());
        }
    };
    let line = import_from(real);
    let file = name_real(name, real);
    if !is_personal {
        notes.edited.push(real.clone());
        notes.steps.push(format!(
            "Claude Code reads {name}, and then no {AGENTS_FILE} that this does not import, so it \
             does not see the block. Add this line to {file}, outside of code:\n\n     {line}\n{}",
            explain_growth(repo, real, &line)?
        ));
        return Ok(());
    }
    let mut step = format!(
        "For whoever has {name}, Claude Code reads that, and then no {AGENTS_FILE} by itself, so \
         it does not see the block. To have it read the one at the top, add this line to {file}, \
         outside of code:\n\n     {line}\n"
    );
    if let Some(other) = find_other_agents_file(repo) {
        let _ = write!(
            step,
            "\n   It then still does not read any other, such as {other}. It reads all of them if \
             that person sets Project instructions to `claude-md-and-agents-md` in its `/config`.\n"
        );
    }
    notes.steps.push(step);
    Ok(())
}

/// The file because of which Claude Code does not read the block, and whether only one
/// person has it.
fn find_in_the_way(repo: &Repo) -> Option<(Own, bool)> {
    let agents = repo.locate(AGENTS_FILE).ok()?;
    let found = [FILE, FILE_IN_FOLDER, PERSONAL_FILE].map(|name| Own {
        name,
        real: repo.locate(name),
    });
    let found = found.into_iter();
    let found = found.filter(|own| !matches!(own.real, Err(ReadError::Missing)));
    let (shared, personal): (Vec<_>, Vec<_>) = found.partition(|own| match own.name {
        FILE_IN_FOLDER => is_listed(repo, &at_the_top(FILE_IN_FOLDER)),
        name => name == FILE,
    });
    // What everybody has must be right without what one person has.
    let is_personal = shared.is_empty();
    let read = if is_personal { personal } else { shared };
    let mut imports = Imports::new(repo);
    let mut loads_agents = |own: &Own| {
        let load = imports.follow(&at_the_top(own.name));
        own.real.as_ref().is_ok_and(|real| *real == agents)
            || load.is_ok_and(|own| own.files.iter().any(|(path, _)| *path == agents))
    };
    if read.iter().any(&mut loads_agents) {
        return None;
    }
    read.into_iter().next().map(|own| (own, is_personal))
}

/// The line that imports AGENTS.md into a file. The path starts in the folder of the file
/// itself, not in that of a symlink to it (D-015).
fn import_from(real: &FilePath) -> String {
    let folders = real.as_ref().components().count() - 1;
    format!("@{}{AGENTS_FILE}", "../".repeat(folders))
}

/// Says which files would be longer than they may be with this line in this file, and what
/// to do about that. Empty if none would.
fn explain_growth(repo: &Repo, real: &FilePath, line: &str) -> Result<String, String> {
    // Somebody may put blank lines around it.
    let mut text = format!("{line}\n\n\n\n").into_bytes();
    text.extend(repo.read(real).unwrap_or_default());
    let is_too_long = |own: &&Measured| own.is_over() && !own.is_excused();
    let now = sizes(repo)?;
    let now: Vec<_> = now.iter().filter(is_too_long).collect();
    let later = sizes(&repo.with([(real, text.as_slice())]))?;
    let is_new = |own: &&Measured| !now.iter().any(|old| old.path == own.path);
    let new: Vec<_> = later.iter().filter(is_too_long).filter(is_new).collect();
    if new.is_empty() {
        return Ok(String::new());
    }
    let mut text = format!(
        "\n   With it, {}, more than allowed. Shorten what is loaded. Or, if a person agrees that \
         it may stay so long, put this below `[files]` in {BASELINE_FILE}, in the place of any line \
         for the same file:\n",
        list_in_words(&new, |own| format!(
            "{} has {}",
            own.path,
            count(own.tokens, "token")
        ))
    );
    for own in new {
        let _ = write!(text, "\n     {}", line_for(&own.path, own.tokens));
    }
    text.push('\n');
    Ok(text)
}

/// An AGENTS.md in a folder without a CLAUDE.md, which Claude Code reads only while there is
/// no CLAUDE.md above it. A CLAUDE.local.md in that folder stops it too, but counts only if
/// everybody has it.
fn find_other_agents_file(repo: &Repo) -> Option<&FilePath> {
    repo.files().iter().find(|own| {
        let path = own.as_ref();
        let is_below = path.parent().is_some_and(|own| own != Path::new(""));
        let has_own = || {
            let beside = |name| FilePath::from_the_top(&path.with_file_name(name));
            is_listed(repo, &beside(FILE))
                || is_listed(repo, &beside(FILE_IN_FOLDER))
                || repo.is_tracked(&beside(PERSONAL_FILE))
        };
        path.file_name() == Some(AGENTS_FILE.as_ref()) && is_below && !has_own()
    })
}
