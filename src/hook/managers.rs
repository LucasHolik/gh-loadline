//! The tools that manage Git hooks, as of December 2026: which of them a repository uses,
//! by files that it has even where nobody has run the tool, and how each runs a command.

use super::{LINES, Way};
use crate::repo::{HookPlace, ReadError, Repo};

const PACKAGE: &str = "package.json";

/// Those whose lines name only `loadline`.
const BLOCKS: &str = "Nobody can commit without Loadline then. If everybody has it as an \
                      extension of gh, write `gh loadline` in place of `loadline`.";

/// What those do first that stash.
const STASHES: &str = "It puts away changes that are not staged first, so this checks what is \
                       committed.";

/// Every one that this repository uses.
pub fn find(repo: &Repo, place: &HookPlace) -> Vec<Way> {
    let mut ways = Vec::new();
    let package = repo.read(PACKAGE).unwrap_or_default();
    let package = String::from_utf8_lossy(&package);
    let key = |name| value_of(&package, name);

    ways.extend(husky(repo, place, key("husky")));
    let vite = place.shared.as_ref().and_then(|own| of_folder(&own.path));
    let vite = vite.filter(|(name, _)| *name == "Vite+");
    if let Some((name, folder)) = vite {
        ways.push(script_in(repo, name, &folder));
    } else if has(repo, ".vite-hooks") {
        ways.push(script_in(repo, "Vite+", ".vite-hooks"));
    }
    if let Some(file) = first(repo, &[".pre-commit-config.yaml", ".pre-commit-config.yml"]) {
        ways.push(pre_commit(repo, &file));
    }
    if has(repo, "prek.toml") {
        ways.push(prek(repo));
    }
    if let Some(file) = first(repo, &lefthook_names()) {
        ways.push(lefthook(repo, &file));
    }
    ways.extend(simple_git_hooks(repo, key("simple-git-hooks")));
    if key("gitHooks") == Some(Value::Object) {
        ways.push(in_json(repo, "yorkie", PACKAGE, "below `gitHooks` in"));
    }
    if let Some(file) = first(repo, &["hk.pkl", ".config/hk.pkl"]) {
        ways.push(Way {
            how: format!(
                "add this in {file} to the `steps` that the hook `pre-commit` uses, its own or those \
                 at the top"
            ),
            lines: "[\"loadline\"] { check = \"loadline check\" }".to_owned(),
            note: format!("{STASHES} {BLOCKS}"),
            ..way(repo, "hk", file)
        });
    }
    if has(repo, ".overcommit.yml") {
        let file = ".overcommit.yml".to_owned();
        ways.push(Way {
            how: format!("add this to {file}, below `PreCommit:` if that is there already"),
            lines: "PreCommit:\n  Loadline:\n    enabled: true\n    command: ['loadline', 'check']"
                .to_owned(),
            note: format!(
                "Then run `overcommit --sign` and `overcommit --sign pre-commit`. {STASHES} {BLOCKS}"
            ),
            ..way(repo, "Overcommit", file)
        });
    }
    ways
}

/// The manager that `core.hooksPath` leads to, if it is one of those that set it, and the
/// folder with the scripts that it runs.
pub fn of_folder(folder: &str) -> Option<(&'static str, String)> {
    let scripts = match folder.strip_suffix("/_") {
        Some(scripts) => scripts,
        // Husky 8 and older.
        None if folder == ".husky" || folder.ends_with("/.husky") => folder,
        None => return None,
    };
    let is_vite = scripts == ".vite-hooks" || scripts.ends_with("/.vite-hooks");
    let name = if is_vite { "Vite+" } else { "Husky" };
    Some((name, scripts.to_owned()))
}

/// Whether a file seems to run `loadline check`, in any of the languages of these tools.
pub fn runs_check(text: &str) -> bool {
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

/// One with nothing said yet about how.
fn way(repo: &Repo, name: &str, file: String) -> Way {
    let text = repo.read(&file).unwrap_or_default();
    Way {
        name: name.to_owned(),
        is_done: runs_check(&String::from_utf8_lossy(&text)),
        file,
        how: String::new(),
        lines: String::new(),
        note: BLOCKS.to_owned(),
    }
}

fn husky(repo: &Repo, place: &HookPlace, key: Option<Value>) -> Option<Way> {
    const NAME: &str = "Husky";
    let chosen = place.shared.as_ref().and_then(|own| of_folder(&own.path));
    if let Some((_, folder)) = chosen.filter(|(name, _)| *name == NAME) {
        return Some(script_in(repo, NAME, &folder));
    }
    if has(repo, ".husky") {
        return Some(script_in(repo, NAME, ".husky"));
    }
    // Version 4 reads these.
    let ends = ["", ".json", ".yaml", ".yml", ".js", ".cjs"];
    let mut names: Vec<_> = ends.iter().map(|end| format!(".huskyrc{end}")).collect();
    names.extend(["husky.config.js", "husky.config.cjs"].map(str::to_owned));
    if let Some(file) = first(repo, &names) {
        return Some(in_json(repo, NAME, &file, "below `hooks` in"));
    }
    match key? {
        Value::Object => Some(in_json(repo, NAME, PACKAGE, "below `husky.hooks` in")),
        Value::Other => Some(script_in(repo, NAME, ".husky")),
    }
}

/// Those that run a shell script from a folder of theirs.
fn script_in(repo: &Repo, name: &str, folder: &str) -> Way {
    let file = format!("{folder}/pre-commit");
    let is_there = has(repo, &file);
    let how = if is_there {
        format!(
            "add this to {file}, above any line that ends the script, such as one with `exit` or \
             `exec`"
        )
    } else {
        format!("create {file} with this")
    };
    let note = if name == "Husky" && !is_there {
        "Husky 8 and older also need `#!/bin/sh` as its first line, and the file to be executable."
    } else {
        ""
    };
    Way {
        how,
        lines: LINES.to_owned(),
        note: note.to_owned(),
        ..way(repo, name, file)
    }
}

/// Those that have a command for each hook in JSON, or in something much like it.
fn in_json(repo: &Repo, name: &str, file: &str, place: &str) -> Way {
    Way {
        how: format!(
            "add this {place} {file}, or put ` && loadline check` after the command that is there"
        ),
        lines: "\"pre-commit\": \"loadline check\"".to_owned(),
        ..way(repo, name, file.to_owned())
    }
}

fn simple_git_hooks(repo: &Repo, key: Option<Value>) -> Option<Way> {
    let ends = ["cjs", "js", "mjs", "json"];
    let names = ["", "."].map(|dot| ends.map(|end| format!("{dot}simple-git-hooks.{end}")));
    let mut way = match first(repo, &names.concat()) {
        Some(file) => in_json(repo, "simple-git-hooks", &file, "to"),
        None => {
            key?;
            let place = "below `simple-git-hooks` in";
            in_json(repo, "simple-git-hooks", PACKAGE, place)
        }
    };
    way.note = format!("Then run `npx simple-git-hooks`. {BLOCKS}");
    Some(way)
}

fn pre_commit(repo: &Repo, file: &str) -> Way {
    let lines = "  - repo: local
    hooks:
      - id: loadline
        name: loadline check
        entry: loadline check
        language: system
        pass_filenames: false
        always_run: true";
    Way {
        how: format!("add this below `repos:` in {file}, with the indent of the entries there"),
        lines: lines.to_owned(),
        note: format!("{STASHES} {BLOCKS}"),
        ..way(repo, "pre-commit", file.to_owned())
    }
}

fn prek(repo: &Repo) -> Way {
    let file = "prek.toml".to_owned();
    let lines = r#"[[repos]]
repo = "local"

[[repos.hooks]]
id = "loadline"
name = "loadline check"
entry = "loadline check"
language = "system"
pass_filenames = false
always_run = true"#;
    Way {
        how: format!("add this at the end of {file}"),
        lines: lines.to_owned(),
        note: format!("{STASHES} {BLOCKS}"),
        ..way(repo, "prek", file)
    }
}

fn lefthook_names() -> Vec<String> {
    let mut names = Vec::new();
    for local in ["", "-local"] {
        for start in ["lefthook", ".lefthook", ".config/lefthook"] {
            for end in ["yml", "yaml", "toml", "json", "jsonc"] {
                names.push(format!("{start}{local}.{end}"));
            }
        }
    }
    names
}

fn lefthook(repo: &Repo, file: &str) -> Way {
    let (lines, form) = match file.rsplit('.').next() {
        Some("yml" | "yaml") => (
            "pre-commit:\n  jobs:\n    - name: loadline\n      run: loadline check\n      \
             only:\n        - run: loadline --version",
            ", below `pre-commit:` and `jobs:` if those are there already",
        ),
        Some("toml") => (
            "[[pre-commit.jobs]]\nname = \"loadline\"\nrun = \"loadline check\"\nonly = [{ run = \
             \"loadline --version\" }]",
            "",
        ),
        _ => (
            "\"pre-commit\": { \"jobs\": [\n  { \"name\": \"loadline\", \"run\": \"loadline \
             check\", \"only\": [{ \"run\": \"loadline --version\" }] }\n] }",
            ", below `pre-commit` and `jobs` if those are there already",
        ),
    };
    Way {
        how: format!("add this to {file}{form}"),
        lines: lines.to_owned(),
        note: "Without Loadline, Lefthook leaves it out and lets the commit through. If everybody \
               has it as an extension of gh, write `gh loadline` in place of `loadline`."
            .to_owned(),
        ..way(repo, "Lefthook", file.to_owned())
    }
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

fn first(repo: &Repo, names: &[impl AsRef<str>]) -> Option<String> {
    let mut names = names.iter().map(AsRef::as_ref);
    names.find(|name| has(repo, name)).map(str::to_owned)
}

#[derive(Clone, Copy, PartialEq)]
enum Value {
    Object,
    Other,
}

/// What kind of value a key has, anywhere in a JSON text. An object counts most: a tool is
/// a key among the dependencies too, with its version.
fn value_of(json: &str, key: &str) -> Option<Value> {
    let quoted = format!("\"{key}\"");
    let values = json.match_indices(&quoted).filter_map(|(at, _)| {
        let rest = json[at + quoted.len()..].trim_start().strip_prefix(':')?;
        let is_object = rest.trim_start().starts_with('{');
        Some(if is_object {
            Value::Object
        } else {
            Value::Other
        })
    });
    values.reduce(|first, own| {
        if first == Value::Object || own == Value::Object {
            Value::Object
        } else {
            Value::Other
        }
    })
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
            assert!(runs_check(text), "{text}");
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
            assert!(!runs_check(text), "{text}");
        }
    }

    #[test]
    fn a_key_is_told_from_other_text() {
        for (json, expected) in [
            (r#"{"husky": {"hooks": {}}}"#, Some(Value::Object)),
            (r#"{"a": {"husky" : "^9"}}"#, Some(Value::Other)),
            (
                r#"{"dev": {"husky": "^4"}, "husky": {"#,
                Some(Value::Object),
            ),
            (r#"{"prepare": "husky"}"#, None),
            (r#"["husky", "é"]"#, None),
            ("", None),
        ] {
            assert!(value_of(json, "husky") == expected, "{json}");
        }
    }

    #[test]
    fn the_folder_of_a_manager_is_known() {
        for (folder, expected) in [
            (".husky/_", Some(("Husky", ".husky"))),
            (".husky", Some(("Husky", ".husky"))),
            ("web/.husky/_", Some(("Husky", "web/.husky"))),
            (".vite-hooks/_", Some(("Vite+", ".vite-hooks"))),
            (".githooks", None),
            ("/home/a/hooks", None),
        ] {
            let found = of_folder(folder);
            let found = found.as_ref().map(|(name, own)| (*name, own.as_str()));
            assert_eq!(found, expected);
        }
    }
}
