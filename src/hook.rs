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
///
/// It asks whether Loadline is there, not whether it works, so that one that crashes stops
/// the commit. An extension that cannot start gives the same exit code as none, so only the
/// list of gh can tell. That refuses to work for whoever has not signed in, unless there is
/// a token, and any will do. `grep -q` would end before gh has written all of it, which
/// counts as a failure in a script with `pipefail`, as somebody's own may be.
const TEXT: &str = r#"#!/bin/sh
# Installed by `loadline init --hook`. It checks the files on disk, not what is staged.

# Apps that are not started from a terminal often lack these folders.
PATH="$PATH:$HOME/.cargo/bin:/opt/homebrew/bin:/usr/local/bin"

# Only `git --git-dir=<folder>` leads here. Without this, Loadline would not find that folder.
[ -e .git ] || export GIT_WORK_TREE="${GIT_WORK_TREE:-.}"

# gh lists its extensions only if it has a token, and any will do.
if command -v loadline >/dev/null 2>&1; then
    loadline check
elif GH_TOKEN=none gh extension list 2>/dev/null | grep "gh loadline[[:space:]]" >/dev/null; then
    gh loadline check
else
    echo "Loadline is not installed, so this commit was not checked." >&2
    echo "To install it, see https://github.com/LucasHolik/gh-loadline" >&2
    exit 0
fi
code=$?
case "$code" in
0) ;;
1 | 2)
    echo "The commit was stopped, because \`loadline check\` failed on the files on disk." >&2
    echo "It does not look at what is staged." >&2
    ;;
*)
    echo "The commit was stopped, because Loadline itself failed, with exit code $code." >&2
    echo "That says nothing about the files." >&2
    ;;
esac
exit "$code"
"#;

/// The line by which a hook of Loadline is known, whatever its version.
const MARK: &str = "# Installed by `loadline init --hook`.";

/// The same for a script that somebody has already, which goes on after it. It works in
/// Husky too, which stops a script at the first command that fails.
const LINES: &str = r#"if command -v loadline >/dev/null 2>&1; then
    loadline check || exit 1
elif GH_TOKEN=none gh extension list 2>/dev/null | grep "gh loadline[[:space:]]" >/dev/null; then
    gh loadline check || exit 1
fi"#;

/// What to do with a script that Git does not run, after its name.
const RUN_IT: &str = "is not executable, so Git ignores it. Make it executable with `chmod +x`";

/// What `init --hook` does about the hook, in words that are safe to print.
pub struct Plan {
    /// Whether the hook is to be created.
    pub is_new: bool,
    /// What is done with it, or was done before.
    pub done: Option<String>,
    /// What is left to do by hand.
    pub step: Option<String>,
    /// Whether that may change files that belong in a commit.
    pub has_edits: bool,
}

/// Something that decides already what runs before a commit, and how to have it run the
/// check.
struct Way {
    /// Such as `Husky`.
    name: String,
    /// What to do, without the full stop or colon at its end.
    how: String,
    /// What to add, if it takes more than a sentence.
    lines: String,
    /// What else there is to know, as whole sentences.
    note: String,
}

/// Works out what to do about the hook, and changes nothing. The error is one or more
/// sentences that are safe to print.
pub fn plan(repo: &Repo) -> Result<Plan, String> {
    let place = repo.pre_commit_hook()?;
    let is_own = place.shared.is_none()
        && matches!(&place.found, Hook::File { text: Some(text), .. } if text.contains(MARK));
    if !is_own && let Some(script) = find_check(repo, &place) {
        return Ok(Plan::done(format!(
            "{script}: runs `loadline check` already, so no other hook was installed"
        )));
    }
    let mut ways = managers::find(repo, &place);
    let mut unusable = None;
    if let Some(shared) = &place.shared
        && managers::script_behind(&place).is_none()
    {
        if shared.is_usable {
            ways.push(in_shared_folder(&place, &shared.reason));
        } else {
            unusable = Some(format!(
                "{}. That is no folder, so Git runs no hooks here, and none was installed. If you \
                 want one, {}, and run `loadline init --hook` again.",
                shared.reason, shared.how_to_undo
            ));
        }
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
        if is_own {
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
        has_edits: !ways.is_empty(),
        ..Plan::step(step)
    })
}

/// The script with the check that Git runs before a commit, if there is one. A file that
/// has commands for other purposes too is none, because the check may be for one of those.
fn find_check(repo: &Repo, place: &HookPlace) -> Option<String> {
    let Hook::File { text, is_run: true } = &place.found else {
        return None;
    };
    if text.as_deref().is_some_and(managers::has_check) {
        return Some(place.path.clone());
    }
    let (_, script) = managers::script_behind(place)?;
    managers::names_check(repo, &script).then_some(script)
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
            has_edits: false,
        }
    }

    fn step(step: String) -> Self {
        Self {
            is_new: false,
            done: None,
            step: Some(step),
            has_edits: false,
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
                ..Plan::done(format!(
                    "{path}: created. `git commit` now runs `loadline check` first in this clone, on \
                     the files on disk, not on what is staged, and stops if that fails. Where \
                     Loadline is not installed, the hook says so and lets the commit through. Git \
                     does not run it for a rebase, or for a merge, cherry-pick or revert without \
                     conflicts, and other clones do not get it, so run `loadline check` in CI too"
                ))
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
    if text == TEXT {
        return if is_run {
            Plan::done(format!("{path}: the hook of Loadline, installed already"))
        } else {
            Plan::step(format!(
                "{path}, the hook of Loadline, {RUN_IT}, or delete it and run `loadline init \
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
    if managers::has_check(text) {
        return Plan::step(format!("{path} has `loadline check`, but {RUN_IT}."));
    }
    let mut step = format!(
        "There is a pre-commit hook already, {path}, so none was installed. {}",
        how_to_add("it")
    );
    if !is_run {
        let _ = write!(step, "\n\n   It {RUN_IT}.");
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
    let whole = format!("#!/bin/sh\n{LINES}");
    let mut note = "Git then runs it in every repository that uses this folder.".to_owned();
    let (how, lines) = match &place.found {
        Hook::Missing => (
            format!("Create {path}, make it executable with `chmod +x`, and put this into it"),
            whole,
        ),
        Hook::NotAFile => (
            format!(
                "Move away what is at {path}, which Git cannot run, create a file there, make it \
                 executable with `chmod +x`, and put this into it"
            ),
            whole,
        ),
        Hook::File { text, is_run } => {
            // One that Git runs would have been found before.
            if text.as_deref().is_some_and(managers::has_check) {
                (
                    format!("{path} has `loadline check`, but {RUN_IT}"),
                    String::new(),
                )
            } else {
                if !is_run {
                    let _ = write!(note, " It {RUN_IT}.");
                }
                (add_to_script(path), LINES.to_owned())
            }
        }
    };
    Way {
        name: format!("a folder of hooks that may not be its own, because {reason}"),
        how,
        lines,
        note,
    }
}

/// How to add lines to a shell script that is there.
fn add_to_script(file: &str) -> String {
    format!(
        "Add this to {file}, above any line that ends the script, such as one with `exit` or `exec`"
    )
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
        let start = if ways.len() > 1 { "\n\n   " } else { " " };
        let _ = write!(text, "{start}{}", own.how);
        if own.lines.is_empty() {
            text.push('.');
        } else {
            let _ = write!(text, ":\n{}", indent(&own.lines));
        }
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
        assert!(managers::has_check(TEXT) && managers::has_check(LINES));
    }
}
