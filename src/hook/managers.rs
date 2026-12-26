//! The tools that manage Git hooks, as of December 2026: which of them a repository uses,
//! by files that it has even where nobody has run the tool, and how to have each run the
//! check. The lines have been tried with the tools. For those with none, it is too much to
//! keep them right.

use super::{LINES, Way, add_to_script};
use crate::repo::{HookPlace, ReadError, Repo};

const PACKAGE: &str = "package.json";

/// One that has a file with commands for each hook.
struct Manager {
    name: &'static str,
    /// Its file has one of these names with one of these ends.
    files: (&'static [&'static str], &'static [&'static str]),
    /// The key in `package.json` that can take the place of that file.
    key: &'static str,
    /// Where the lines go, with `{}` for the file.
    how: &'static str,
    lines: &'static str,
    note: &'static str,
}

const LEFTHOOK: &[&str] = &[
    "lefthook",
    ".lefthook",
    ".config/lefthook",
    "lefthook-local",
    ".lefthook-local",
    ".config/lefthook-local",
];
const LEFTHOOK_NOTE: &str = "Without Loadline, Lefthook leaves it out and lets the commit through. \
                             If everybody has it as an extension of gh, write `gh loadline` in \
                             place of `loadline`.";
const PRE_COMMIT_NOTE: &str = "It puts away changes that are not staged first, so this checks what \
                               is committed. Nobody can commit without Loadline then. If everybody \
                               has it as an extension of gh, write `gh loadline` in place of \
                               `loadline`.";

/// Lefthook has a row for each format. They stand together, because only the first that a
/// repository has a file for counts.
const MANAGERS: &[Manager] = &[
    only_named("Vite+", &[".vite-hooks"], &["/pre-commit", ""], ""),
    Manager {
        name: "pre-commit",
        files: (&[".pre-commit-config"], &[".yaml", ".yml"]),
        how: "add this below `repos:` in {}, with the indent of the entries there",
        lines: "  - repo: local
    hooks:
      - id: loadline
        name: loadline check
        entry: loadline check
        language: system
        pass_filenames: false
        always_run: true",
        note: PRE_COMMIT_NOTE,
        key: "",
    },
    Manager {
        name: "prek",
        files: (&["prek"], &[".toml"]),
        how: "add this at the end of {}",
        lines: r#"[[repos]]
repo = "local"

[[repos.hooks]]
id = "loadline"
name = "loadline check"
entry = "loadline check"
language = "system"
pass_filenames = false
always_run = true"#,
        note: PRE_COMMIT_NOTE,
        key: "",
    },
    Manager {
        name: "Lefthook",
        files: (LEFTHOOK, &[".yml", ".yaml"]),
        how: "add this to {}, below `pre-commit:` and `jobs:` if those are there already",
        lines: "pre-commit:
  jobs:
    - name: loadline
      run: loadline check
      only:
        - run: loadline --version",
        note: LEFTHOOK_NOTE,
        key: "",
    },
    Manager {
        name: "Lefthook",
        files: (LEFTHOOK, &[".toml"]),
        how: "add this to {}",
        lines: r#"[[pre-commit.jobs]]
name = "loadline"
run = "loadline check"
only = [{ run = "loadline --version" }]"#,
        note: LEFTHOOK_NOTE,
        key: "",
    },
    Manager {
        name: "Lefthook",
        files: (LEFTHOOK, &[".json", ".jsonc"]),
        how: "add this to {}, below `pre-commit` and `jobs` if those are there already",
        lines: r#""pre-commit": { "jobs": [
  { "name": "loadline", "run": "loadline check", "only": [{ "run": "loadline --version" }] }
] }"#,
        note: LEFTHOOK_NOTE,
        key: "",
    },
    Manager {
        name: "simple-git-hooks",
        files: (
            &["simple-git-hooks", ".simple-git-hooks"],
            &[".cjs", ".js", ".mjs", ".json"],
        ),
        key: "simple-git-hooks",
        how: "add this to the hooks of simple-git-hooks in {}, or put ` && loadline check` after \
              the command that `pre-commit` has there",
        lines: r#""pre-commit": "loadline check""#,
        note: "Then run `npx simple-git-hooks`. Nobody can commit without Loadline then. If \
               everybody has it as an extension of gh, write `gh loadline` in place of `loadline`.",
    },
    only_named("yorkie", &[], &[], "gitHooks"),
    only_named("hk", &["hk", ".config/hk"], &[".pkl"], ""),
    only_named("Overcommit", &[".overcommit"], &[".yml"], ""),
];

/// One that is only told to run the check.
const fn only_named(
    name: &'static str,
    starts: &'static [&'static str],
    ends: &'static [&'static str],
    key: &'static str,
) -> Manager {
    Manager {
        name,
        files: (starts, ends),
        key,
        how: "",
        lines: "",
        note: "",
    }
}

/// Every one that this repository uses.
pub fn find(repo: &Repo, place: &HookPlace) -> Vec<Way> {
    let package = repo.read(PACKAGE).unwrap_or_default();
    let package = String::from_utf8_lossy(&package);
    let package = keys_of(&package);
    let script = script_behind(place);
    let mut ways: Vec<_> = husky(repo, place, &package).into_iter().collect();
    for manager in MANAGERS {
        let chosen = script.as_ref().filter(|(name, _)| *name == manager.name);
        let file = chosen
            .map(|(_, script)| script.clone())
            .or_else(|| first(repo, manager.files))
            .or_else(|| is_used(&package, manager.key).then(|| PACKAGE.to_owned()));
        let is_known = ways.last().is_some_and(|own| own.name == manager.name);
        if let Some(file) = file.filter(|_| !is_known) {
            ways.push(explain(repo, manager, &file));
        }
    }
    ways
}

/// The script that a hook runs which one of these made in a folder of its own, where
/// `core.hooksPath` leads, and the name of the manager.
pub fn script_behind(place: &HookPlace) -> Option<(&'static str, String)> {
    let folder = place.shared.as_ref()?.path.strip_suffix("/_")?;
    let is_vite = folder == ".vite-hooks" || folder.ends_with("/.vite-hooks");
    let name = if is_vite { "Vite+" } else { "Husky" };
    Some((name, format!("{folder}/pre-commit")))
}

/// Whether a file of the repository names `loadline check`, as far as `has_check` can tell.
pub fn names_check(repo: &Repo, file: &str) -> bool {
    let text = repo.read(file).unwrap_or_default();
    has_check(&String::from_utf8_lossy(&text))
}

/// Whether a text names `loadline check` outside a comment, in any of the languages of these tools.
pub fn has_check(text: &str) -> bool {
    let is_comment = |line: &&str| {
        let line = line.trim_start();
        line.starts_with('#') || line.starts_with("//")
    };
    text.lines().filter(|line| !is_comment(line)).any(|line| {
        let words = line.split(|letter: char| {
            !letter.is_alphanumeric() && !matches!(letter, '-' | '_' | '.' | '/' | '\\')
        });
        let words: Vec<_> = words.filter(|own| !own.is_empty()).collect();
        words.windows(2).any(|pair| {
            let program = pair[0].rsplit(['/', '\\']).next().unwrap_or_default();
            matches!(program, "loadline" | "loadline.exe") && pair[1] == "check"
        })
    })
}

fn explain(repo: &Repo, manager: &Manager, file: &str) -> Way {
    let how = if manager.lines.is_empty() {
        format!(
            "have {} run `loadline check` before a commit, in {file}",
            manager.name
        )
    } else {
        manager.how.replace("{}", file)
    };
    let how = if names_check(repo, file) {
        // It may be for another hook, or for something else altogether.
        format!(
            "{file} names `loadline check` already. If that is not what runs before a commit, {how}"
        )
    } else {
        how[..1].to_uppercase() + &how[1..]
    };
    Way {
        name: manager.name.to_owned(),
        how,
        lines: manager.lines.to_owned(),
        note: manager.note.to_owned(),
    }
}

/// Husky runs a shell script from a folder of its own. Only version 4 and older have a file
/// with commands.
fn husky(repo: &Repo, place: &HookPlace, package: &[Key]) -> Option<Way> {
    const NAME: &str = "Husky";
    let old = (
        &[".huskyrc", "husky.config"][..],
        &["", ".json", ".yaml", ".yml", ".js", ".cjs"][..],
    );
    let chosen = script_behind(place).filter(|(name, _)| *name == NAME);
    let is_chosen = chosen.is_some();
    let mut old_file = None;
    let file = chosen.map_or(".husky/pre-commit".to_owned(), |(_, script)| script);
    if !is_chosen && !has(repo, ".husky") {
        let key = package.contains(&(None, "husky"));
        old_file = first(repo, old).or_else(|| key.then(|| PACKAGE.to_owned()));
        if old_file.is_none() && !is_used(package, "husky") {
            return None;
        }
    }
    if place.path == file {
        // Version 8 and older have Git run the script itself.
        return None;
    }
    let way = |how, lines: &str, note| Way {
        name: NAME.to_owned(),
        how,
        lines: lines.to_owned(),
        note,
    };
    if names_check(repo, &file) {
        // One that Git runs would have been found before.
        let how = format!(
            "{file} has `loadline check`, but Git does not run that script in this clone. Set up \
             Husky here, usually with `npm install`"
        );
        return Some(way(how, "", String::new()));
    }
    let is_there = has(repo, &file);
    let how = if is_there {
        add_to_script(&file)
    } else {
        format!("Create {file} with this")
    };
    let note = if let Some(old) = old_file {
        format!(
            "Husky 4 and older do not read that file. For them, add `\"pre-commit\": \"loadline \
             check\"` to the `hooks` of Husky in {old} instead."
        )
    } else if is_there || is_chosen {
        String::new()
    } else {
        "Husky 8 and older also need `#!/bin/sh` as its first line, and the file to be executable."
            .to_owned()
    };
    Some(way(how, LINES, note))
}

/// Whether the repository has something with this name, which a sparse checkout may have
/// left out.
fn has(repo: &Repo, name: &str) -> bool {
    !matches!(repo.locate(name), Err(ReadError::Missing))
        || repo.left_out().iter().any(|own| {
            let path = own.as_ref();
            path.starts_with(name)
        })
}

/// The first file that is there, of these names with these ends.
fn first(repo: &Repo, (names, ends): (&[&str], &[&str])) -> Option<String> {
    let files = names
        .iter()
        .flat_map(|name| ends.iter().map(move |end| format!("{name}{end}")));
    files.into_iter().find(|file| has(repo, file))
}

/// Whether a package has this key at the top, or depends on something with this name.
fn is_used(package: &[Key], name: &str) -> bool {
    let places = [
        None,
        Some("dependencies"),
        Some("devDependencies"),
        Some("optionalDependencies"),
    ];
    !name.is_empty() && places.iter().any(|place| package.contains(&(*place, name)))
}

/// A key of a JSON object, after the key at the top that it is below, if it is below one.
type Key<'a> = (Option<&'a str>, &'a str);

/// The keys at the top of a JSON object, and those in the objects there. Escapes stay as
/// they are. Nothing is copied, because a long key may have very many below it.
fn keys_of(json: &str) -> Vec<Key<'_>> {
    let mut keys = Vec::new();
    let mut above = None;
    let mut depth = 0_usize;
    let mut rest = json;
    while let Some(at) = rest.find(['"', '{', '}', '[', ']']) {
        let mark = rest.as_bytes()[at];
        rest = &rest[at + 1..];
        match mark {
            b'"' => {
                let mut is_escaped = false;
                let end = rest.find(|letter| {
                    let is_end = letter == '"' && !is_escaped;
                    is_escaped = letter == '\\' && !is_escaped;
                    is_end
                });
                let Some(end) = end else { break };
                let text = &rest[..end];
                rest = &rest[end + 1..];
                if !rest.trim_start().starts_with(':') {
                    continue;
                }
                if depth == 1 {
                    above = Some(text);
                    keys.push((None, text));
                } else if depth == 2 {
                    keys.push((above, text));
                }
            }
            b'{' | b'[' => depth += 1,
            _ => depth = depth.saturating_sub(1),
        }
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_is_found_in_every_language() {
        for text in [
            "loadline check",
            "npm test && loadline check --strict",
            "  if x; then gh loadline check || exit 1; fi",
            "    command: ['loadline', 'check']",
            "\"pre-commit\": \"loadline check\",",
            "C:\\bin\\loadline.exe check",
            "node_modules/.bin/loadline check",
        ] {
            assert!(has_check(text), "{text}");
        }
        for text in [
            "",
            "# loadline check",
            "  // loadline check",
            "loadline context",
            "my-loadline check",
            "loadline\ncheck",
            "loadline-check",
        ] {
            assert!(!has_check(text), "{text}");
        }
    }

    #[test]
    fn a_key_is_told_from_other_text() {
        for (json, expected) in [
            (
                r#"{"husky": {"hooks": {"a": 1}}}"#,
                &[(None, "husky"), (Some("husky"), "hooks")][..],
            ),
            (
                r#"{"a": {"b" : "^9"}, "c":1}"#,
                &[(None, "a"), (Some("a"), "b"), (None, "c")],
            ),
            (r#"{"a": [{"b": 1}], "c": {}}"#, &[(None, "a"), (None, "c")]),
            (
                r#"{"a": "\"b\": {", "c": "\\", "d": 1}"#,
                &[(None, "a"), (None, "c"), (None, "d")],
            ),
            (r#"["husky", "é"]}} "a"#, &[]),
            ("", &[]),
        ] {
            assert_eq!(keys_of(json), expected, "{json}");
        }
    }
}
