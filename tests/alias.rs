//! E-103. Paths that somebody gives to Loadline as an alias of Git. Git runs such an
//! alias from the top of the repository, wherever the person is.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use common::{Run, Sandbox, assert_failure, run, write};
use serde_json::{Value, json};

/// The binary, for a shell. Git for Windows brings its own, which takes these slashes.
fn binary() -> String {
    let path = env!("CARGO_BIN_EXE_loadline");
    let path = if cfg!(windows) {
        path.replace('\\', "/")
    } else {
        path.to_owned()
    };
    format!("'{}'", path.replace('\'', r"'\''"))
}

fn decision(id: &str, paths: &str) -> String {
    format!("---\nid: {id}\ntitle: T\nstatus: accepted\npaths: [{paths}]\n---\n\nText.\n")
}

/// A repository with the alias, in which `both.rs` is at the top and in `src`.
fn repo(sandbox: &Sandbox) -> PathBuf {
    let repo = sandbox.repo("repo");
    for path in [
        "both.rs",
        "top.rs",
        "src/both.rs",
        "src/own.rs",
        "src/a b/deep.rs",
    ] {
        write(&repo, path, "");
    }
    write(
        &repo,
        "docs/decisions/D-001-a.md",
        decision("D-001", "src/**"),
    );
    sandbox.commit(&repo);
    let alias = format!("!{}", binary());
    sandbox.git(&repo, &["config", "--global", "alias.loadline", &alias]);
    repo
}

fn alias(sandbox: &Sandbox, folder: &Path, args: &[&str]) -> Command {
    let mut command = sandbox.command("git", folder);
    command.arg("loadline").args(args);
    command
}

#[track_caller]
fn json_of(run: &Run) -> Value {
    serde_json::from_str(&run.stdout).unwrap_or_else(|error| panic!("{error}: {run:?}"))
}

/// The paths that `context` understood.
#[track_caller]
fn asked(command: &mut Command) -> Value {
    json_of(&run(command))["paths"].take()
}

/// Installs a hook that writes what `context` says about these paths to `../out`.
/// Git for Windows runs hooks with its own shell, and needs no permission to do so.
fn add_hook(repo: &Path, name: &str, paths: &str) {
    let script = format!("#!/bin/sh\n{} context --json {paths} > ../out\n", binary());
    let hook = format!(".git/hooks/{name}");
    write(repo, &hook, script);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(repo.join(hook), fs::Permissions::from_mode(0o755)).unwrap();
    }
}

#[test]
fn paths_lead_from_the_folder_where_git_was_run() {
    let sandbox = Sandbox::new();
    let repo = repo(&sandbox);
    sandbox.git(&repo, &["worktree", "add", "--quiet", "../linked"]);
    // As it is without an alias, in the main working tree and in a linked one.
    for top in [repo.clone(), sandbox.path("linked")] {
        let full = top.join("src/own.rs");
        for (folder, paths) in [
            ("src", &["own.rs", "both.rs", "../top.rs", "./a b/"][..]),
            ("src", &["."]),
            ("src", &["new.rs", "../docs"]),
            ("src", &[full.to_str().unwrap()]),
            ("src/a b", &["deep.rs", "../own.rs"]),
            ("", &["both.rs", "src/own.rs", "."]),
        ] {
            let folder = top.join(folder);
            let args = [&["context", "--json"], paths].concat();
            let direct = run(&mut sandbox.loadline(&folder, &args));
            assert_eq!(direct.code, Some(0), "{direct:?}");
            let through = run(&mut alias(&sandbox, &folder, &args));
            assert_eq!(through.code, Some(0), "{through:?}");
            assert_eq!(through.stdout, direct.stdout, "{paths:?}");
        }
        let args = ["context", "--json", "both.rs"];
        let own = asked(&mut alias(&sandbox, &top.join("src"), &args));
        assert_eq!(own, json!(["src/both.rs"]));
    }
    let mut from_the_top = sandbox.command("git", &repo);
    from_the_top.args(["-C", "src", "loadline", "context", "--json", "both.rs"]);
    assert_eq!(asked(&mut from_the_top), json!(["src/both.rs"]));
}

#[test]
fn the_commands_that_need_a_file_find_it_too() {
    let sandbox = Sandbox::new();
    let repo = repo(&sandbox);
    write(
        &repo,
        "docs/log.md",
        "## Accepted\n\n### D-002. A title\n\nText.\n",
    );
    write(&repo, "docs/decisions/D-001-b.md", decision("D-001", ""));
    let docs = repo.join("docs");
    let run_there = |args: &[&str]| run(&mut alias(&sandbox, &docs, args));

    let import = run_there(&["import", "log.md"]);
    assert_eq!(import.code, Some(0), "{import:?}");
    let renumber = run_there(&["renumber", "decisions/D-001-b.md"]);
    assert_eq!(renumber.code, Some(0), "{renumber:?}");
    assert!(!repo.join("docs/decisions/D-001-b.md").exists());

    for (args, file) in [
        (["import", "gone.md"], "the log"),
        (["renumber", "gone.md"], "the record"),
    ] {
        let expected = format!(
            "gone.md does not exist. It was looked up from docs, the folder where Git was run. \
             Write the path of {file} from there."
        );
        assert_failure(&run_there(&args), &[&expected]);
        let direct = run(&mut sandbox.loadline(&docs, &args));
        let expected =
            format!("gone.md does not exist. Write the path of {file} from the current folder.");
        assert_failure(&direct, &[&expected]);
    }

    // A pattern is from the top, but the path that somebody meant is suggested.
    let new = ["new", "decision", "A title", "--path", "own.rs"];
    let new = run(&mut alias(&sandbox, &repo.join("src"), &new));
    assert_eq!(new.code, Some(0), "{new:?}");
    assert!(
        new.stderr.contains("If you meant \"src/own.rs\""),
        "{new:?}"
    );
}

/// Git gives its hooks the same variable, but they start at the top, and so do their
/// paths.
#[test]
fn paths_in_a_hook_still_lead_from_the_top() {
    let sandbox = Sandbox::new();
    let repo = repo(&sandbox);
    let src = repo.join("src");
    let out = || fs::read_to_string(sandbox.path("out")).unwrap();
    let paths = |text: &str| serde_json::from_str::<Value>(text).unwrap()["paths"].take();

    add_hook(&repo, "pre-commit", "both.rs top.rs new.rs");
    write(&repo, "src/own.rs", "changed");
    sandbox.commit(&src);
    assert_eq!(paths(&out()), json!(["both.rs", "top.rs", "new.rs"]));

    // Nothing says that this one is no alias, apart from what exists.
    add_hook(&repo, "post-checkout", "top.rs src/own.rs");
    sandbox.git(&src, &["checkout", "--quiet", "-b", "other"]);
    assert_eq!(paths(&out()), json!(["top.rs", "src/own.rs"]));
    let gaps = serde_json::from_str::<Value>(&out()).unwrap()["gaps"].take();
    let expected = json!([
        "src/top.rs does not exist, so this is about top.rs, from the top of the repository.",
        "src/src/own.rs does not exist, so this is about src/own.rs, from the top of the \
         repository.",
    ]);
    assert_eq!(gaps, expected);
}

/// A file that was deleted can still be asked about, so nothing takes its place.
#[test]
fn a_deleted_file_is_not_mistaken_for_one_at_the_top() {
    let sandbox = Sandbox::new();
    let repo = repo(&sandbox);
    fs::remove_file(repo.join("src/both.rs")).unwrap();
    let args = ["context", "--json", "both.rs"];
    let run = run(&mut alias(&sandbox, &repo.join("src"), &args));
    let value = json_of(&run);
    assert_eq!(value["paths"], json!(["src/both.rs"]));
    assert_eq!(value["missing_paths"], json!(["src/both.rs"]));
}

/// Git knows the file only by its path without the symlink.
///
/// Creating symlinks on Windows needs a privilege that a user may not have.
#[cfg(unix)]
#[test]
fn a_deleted_file_behind_a_symlink_is_not_mistaken_for_one_at_the_top() {
    let sandbox = Sandbox::new();
    let repo = repo(&sandbox);
    write(&repo, "link/deep.rs", "");
    std::os::unix::fs::symlink("a b", repo.join("src/link")).unwrap();
    sandbox.commit(&repo);
    fs::remove_file(repo.join("src/a b/deep.rs")).unwrap();
    let args = ["context", "--json", "link/deep.rs"];
    let direct = run(&mut sandbox.loadline(&repo.join("src"), &args));
    let through = run(&mut alias(&sandbox, &repo.join("src"), &args));
    assert_eq!(through.stdout, direct.stdout);
    let value = json_of(&through);
    assert_eq!(value["paths"], json!(["src/link/deep.rs"]));
}

/// The variable may be left over from another program, or be nonsense.
#[test]
fn a_prefix_that_cannot_be_from_an_alias_changes_nothing() {
    let sandbox = Sandbox::new();
    let repo = repo(&sandbox);
    let top = repo.to_str().unwrap();
    let args = ["context", "--json", "both.rs"];
    let with = |folder: &Path, args: &[&str], variables: &[(&str, &str)]| {
        let mut command = sandbox.loadline(folder, args);
        run(command.envs(variables.iter().copied()))
    };
    // The one that works, or the rest would prove nothing.
    let value = json_of(&with(&repo, &args, &[("GIT_PREFIX", "src/")]));
    assert_eq!(value["paths"], json!(["src/both.rs"]));

    let expected = with(&repo, &args, &[]);
    let full = format!("{top}/src/");
    let src = ("GIT_PREFIX", "src/");
    for variables in [
        &[("GIT_PREFIX", "")][..],
        &[("GIT_PREFIX", &full)],
        &[("GIT_PREFIX", "..")],
        &[("GIT_PREFIX", "src/../../")],
        &[("GIT_PREFIX", "gone/")],
        &[("GIT_PREFIX", "src/own.rs")],
        &[("GIT_PREFIX", "//server.invalid/share/")],
        &[src, ("GIT_INDEX_FILE", ".git/index")],
        &[src, ("GIT_REFLOG_ACTION", "merge other")],
        &[src, ("GIT_SEQUENCE_EDITOR", ":")],
    ] {
        let own = with(&repo, &args, variables);
        assert_eq!(own.stdout, expected.stdout, "{variables:?}");
    }
    // The current folder is not where Git starts an alias.
    let deep = repo.join("src/a b");
    for prefix in ["src/", "src/a b/"] {
        let args = ["context", "--json", "deep.rs"];
        let own = json_of(&with(&deep, &args, &[("GIT_PREFIX", prefix)]));
        assert_eq!(own["paths"], json!(["src/a b/deep.rs"]));
    }
    // Loadline passes it on to the Git that it runs, which has to make no difference.
    for args in [
        &["check", "--json"][..],
        &["context", "--changed", "--json"],
    ] {
        let expected = with(&repo, args, &[]);
        for prefix in ["src/", "gone/", &full, "../"] {
            let own = with(&repo, args, &[("GIT_PREFIX", prefix)]);
            assert_eq!(own.stdout, expected.stdout, "{args:?} {prefix}");
        }
    }
}

/// Whoever runs a program from an alias may go to another folder in it first.
#[test]
fn a_prefix_that_is_left_over_does_not_hide_the_current_folder() {
    let sandbox = Sandbox::new();
    let repo = repo(&sandbox);
    write(&repo, "src/a b/both.rs", "");
    let args = ["context", "--json", "both.rs"];
    // The file is in every one of these folders.
    for (folder, prefix, expected) in [
        ("src/a b", "src/", "src/a b/both.rs"),
        ("src", "src/a b/", "src/both.rs"),
        ("", "src/a b/", "src/a b/both.rs"),
    ] {
        let mut command = sandbox.loadline(&repo.join(folder), &args);
        let own = asked(command.env("GIT_PREFIX", prefix));
        assert_eq!(own, json!([expected]), "{folder} {prefix}");
    }
}

/// Only the value that a rebase sets gives one away.
#[test]
fn an_editor_for_rebases_changes_nothing_for_an_alias() {
    let sandbox = Sandbox::new();
    let repo = repo(&sandbox);
    let args = ["context", "--json", "both.rs"];
    let mut command = alias(&sandbox, &repo.join("src"), &args);
    let own = asked(command.env("GIT_SEQUENCE_EDITOR", "vim"));
    assert_eq!(own, json!(["src/both.rs"]));
}

/// Somebody who did use an alias was in another folder than the current one.
#[test]
fn an_error_says_where_the_path_was_looked_up() {
    let sandbox = Sandbox::new();
    let repo = repo(&sandbox);
    let src = repo.join("src");
    for (args, file) in [
        (["import", "gone.md"], "the log"),
        (["renumber", "gone.md"], "the record"),
    ] {
        let mut command = alias(&sandbox, &src, &args);
        let expected = format!(
            "gone.md does not exist. It was looked up from the top of the repository. Write the \
             path of {file} from there."
        );
        let run = run(command.env("GIT_SEQUENCE_EDITOR", ":"));
        assert_failure(&run, &[&expected]);
    }
    // A full path was not looked up from any folder. It may be long, and then it is cut.
    let full = repo.join("gone.md");
    let run = run(&mut alias(
        &sandbox,
        &src,
        &["import", full.to_str().unwrap()],
    ));
    assert_failure(
        &run,
        &["does not exist. Write the path of the log from the current folder."],
    );
}
