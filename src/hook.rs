//! The pre-commit hook that `init --hook` installs. Where something else decides what runs
//! before a commit, it only says what to add there. Its child `hook/managers.rs` knows the
//! tools that do.

mod managers;

use std::fmt::Write;

use crate::repo::{Hook, HookPlace, Repo};
use crate::text::list_in_words;

/// The hook. It is a program for `sh`, also on Windows, where Git brings one, and must have
/// no carriage return.
///
/// Git runs it at the top of the working tree, and it must stay there: `GIT_WORK_TREE` may
/// be a dot (E-035).
const TEXT: &str = r#"#!/bin/sh
# Installed by `loadline init --hook`. It checks the files on disk, not what is staged.

# Apps that are not started from a terminal often lack these folders.
PATH="$PATH:$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin"

# Only `git --git-dir=<folder>` leads here. Without this, Loadline would not find that folder.
[ -e .git ] || export GIT_WORK_TREE="${GIT_WORK_TREE:-.}"

if command -v loadline >/dev/null 2>&1; then
    loadline check
elif gh loadline --version >/dev/null 2>&1; then
    gh loadline check
else
    echo "Loadline is not installed, so this commit was not checked." >&2
    echo "To install it, see https://github.com/LucasHolik/gh-loadline" >&2
    exit 0
fi
code=$?
if [ "$code" -ne 0 ]; then
    echo "The commit was stopped, because \`loadline check\` failed on the files on disk." >&2
    echo "It does not look at what is staged." >&2
fi
exit "$code"
"#;

/// The line by which a hook of Loadline is known, whatever its version.
const MARK: &str = "# Installed by `loadline init --hook`.";

/// The same for a script that somebody has already, which goes on after it. It works in
/// Husky too, which stops a script at the first command that fails.
const LINES: &str = "\
if loadline --version >/dev/null 2>&1; then loadline check || exit 1
elif gh loadline --version >/dev/null 2>&1; then gh loadline check || exit 1; fi";

/// What `init --hook` does about the hook, in words that are safe to print.
pub struct Plan {
    /// Whether the hook is to be created.
    pub is_new: bool,
    /// What is done with it, or was done before.
    pub done: Option<String>,
    /// What is left to do by hand.
    pub step: Option<String>,
}

/// Something that decides already what runs before a commit, and how to have it run the
/// check.
struct Way {
    /// Such as `Husky`.
    name: String,
    /// The file that has to name the command.
    file: String,
    /// Where to put the lines, as a sentence without its end.
    how: String,
    lines: String,
    /// What else there is to know, as whole sentences.
    note: String,
    /// Whether the file runs the check already.
    is_done: bool,
}

/// Works out what to do about the hook, and changes nothing. The error is one or more
/// sentences that are safe to print.
pub fn plan(repo: &Repo) -> Result<Plan, String> {
    let place = repo.pre_commit_hook()?;
    let is_own = matches!(&place.found, Hook::File { text: Some(text), .. } if text.contains(MARK));
    let mut ways = managers::find(repo, &place);
    let is_managed = place
        .shared
        .as_ref()
        .is_some_and(|own| managers::of_folder(&own.path).is_some());
    let mut unusable = None;
    if let Some(shared) = &place.shared
        && !is_managed
    {
        if shared.is_usable {
            ways.push(in_shared_folder(&place, &shared.reason));
        } else {
            unusable = Some(format!(
                "{}. That is no folder, so Git runs no hooks here, and none was installed. If you \
                 want one, remove that setting, which `git config --show-origin \
                 core.hooksPath` finds, and run `loadline init --hook` again.",
                shared.reason
            ));
        }
    }
    if let Some(done) = ways.iter().find(|own| own.is_done) {
        return Ok(Plan::done(format!(
            "{}: runs `loadline check` already, so no other hook was installed",
            done.file
        )));
    }
    if ways.is_empty() && unusable.is_none() {
        return Ok(in_own_folder(&place, is_own));
    }
    let mut step = unusable.unwrap_or_default();
    if !ways.is_empty() {
        if !step.is_empty() {
            step.push_str("\n\n   ");
        }
        step.push_str(&explain_ways(&ways));
        if place.shared.is_none() && is_own {
            let _ = write!(
                step,
                "\n\n   Then delete {}, which `loadline init --hook` installed before. Such tools \
                 ignore a hook that is not theirs, replace it or remove it.",
                place.path
            );
        }
        step.push('\n');
    }
    Ok(Plan {
        is_new: false,
        done: None,
        step: Some(step),
    })
}

/// Creates the hook that a plan promised. The error is one or more sentences that are safe
/// to print, and then there is none.
pub fn install(repo: &Repo) -> Result<(), String> {
    repo.create_pre_commit_hook(TEXT)
}

impl Plan {
    fn done(done: String) -> Self {
        Self {
            is_new: false,
            done: Some(done),
            step: None,
        }
    }

    fn step(step: String) -> Self {
        Self {
            is_new: false,
            done: None,
            step: Some(step),
        }
    }
}

/// Where the hook goes into the folder of this repository, if there is none.
fn in_own_folder(place: &HookPlace, is_own: bool) -> Plan {
    let path = &place.path;
    let (text, is_run) = match &place.found {
        Hook::Missing => {
            return Plan {
                is_new: true,
                done: Some(format!(
                    "{path}: created. Before each commit in this clone, it runs `loadline check` on \
                     the files on disk, not on what is staged, and stops the commit if that fails. \
                     Where Loadline is not installed, it says so and lets the commit through. Other \
                     clones do not get it, so run `loadline check` in CI too"
                )),
                step: None,
            };
        }
        Hook::NotAFile => {
            return Plan::step(format!(
                "There is something at {path} already that Git cannot run, such as a folder or a \
                 link that leads nowhere, so no hook was installed. Move it away, then run \
                 `loadline init --hook` again."
            ));
        }
        Hook::File { text, is_run } => (text.as_deref().unwrap_or_default(), *is_run),
    };
    let run_it = "is not executable, so Git ignores it. Make it executable with `chmod +x`";
    if text == TEXT {
        return if is_run {
            Plan::done(format!("{path}: the hook of Loadline, installed already"))
        } else {
            Plan::step(format!(
                "{path}, the hook of Loadline, {run_it}, or delete it and run `loadline init \
                 --hook` again."
            ))
        };
    }
    if is_own {
        return Plan::step(format!(
            "{path} is a hook of Loadline, but not the one of this version, or somebody has edited \
             it, so it stays as it is. To replace it, delete it and run `loadline init --hook` \
             again."
        ));
    }
    let is_done = managers::runs_check(text);
    if is_done && is_run {
        return Plan::done(format!(
            "{path}: runs `loadline check` already, so it stays as it is"
        ));
    }
    if is_done {
        return Plan::step(format!("{path} runs `loadline check`, but {run_it}."));
    }
    let mut step = format!(
        "There is a pre-commit hook already, {path}, so none was installed. {}",
        how_to_add("it")
    );
    if !is_run {
        let _ = write!(step, "\n\n   It {run_it}.");
    }
    step.push('\n');
    Plan::step(step)
}

/// How to have a script run the check, with the lines. `file` is what to call it.
fn how_to_add(file: &str) -> String {
    format!(
        "If it is a shell script, add this to {file}, above any line that ends the script, such as \
         one with `exit` or `exec`:\n{}\n\n   If not, have it run `loadline check`, and stop the \
         commit if that fails.",
        indent(LINES)
    )
}

/// The way for a folder that `core.hooksPath` or a link leads to.
fn in_shared_folder(place: &HookPlace, reason: &str) -> Way {
    let path = &place.path;
    let every = "Git then runs it in every repository that uses this folder.";
    let (how, lines, note, text) = match &place.found {
        Hook::Missing => (
            format!("create {path}, make it executable with `chmod +x`, and put this into it"),
            format!("#!/bin/sh\n{LINES}"),
            every.to_owned(),
            None,
        ),
        Hook::File { text, is_run } => {
            let mut note = every.to_owned();
            if !is_run {
                note.push_str(
                    " It is not executable, so Git ignores it until you change that with `chmod \
                     +x`.",
                );
            }
            (
                format!(
                    "add this to {path}, above any line that ends the script, such as one with \
                     `exit` or `exec`"
                ),
                LINES.to_owned(),
                note,
                text.as_deref().filter(|_| *is_run),
            )
        }
        Hook::NotAFile => (
            format!(
                "move away what is at {path}, which Git cannot run, create a file there, make it \
                 executable with `chmod +x`, and put this into it"
            ),
            format!("#!/bin/sh\n{LINES}"),
            every.to_owned(),
            None,
        ),
    };
    Way {
        name: format!("a folder of hooks that may not be its own, because {reason}"),
        file: path.clone(),
        how,
        lines,
        note,
        is_done: text.is_some_and(managers::runs_check),
    }
}

fn explain_ways(ways: &[Way]) -> String {
    let mut text = format!(
        "This repository uses {}, so no hook was installed.",
        list_in_words(ways, |own| own.name.clone())
    );
    if ways.len() > 1 {
        text.push_str(" Do one of these, for whichever runs before a commit here.");
    }
    for own in ways {
        let how = &own.how;
        let how = how[..1].to_uppercase() + &how[1..];
        let start = if ways.len() > 1 { "\n\n   " } else { " " };
        let _ = write!(text, "{start}{how}:\n{}", indent(&own.lines));
        if !own.note.is_empty() {
            let _ = write!(text, "\n\n   {}", own.note);
        }
    }
    text
}

/// Lines to use as they are, below an empty one.
fn indent(lines: &str) -> String {
    let mut text = String::new();
    for line in lines.lines() {
        text.push('\n');
        if !line.is_empty() {
            text.push_str("     ");
            text.push_str(line);
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hook_is_known_by_its_mark_and_has_no_carriage_return() {
        assert!(TEXT.starts_with(&format!("#!/bin/sh\n{MARK}")));
        assert!(TEXT.is_ascii() && !TEXT.contains('\r'));
        assert!(managers::runs_check(TEXT) && managers::runs_check(LINES));
    }
}
