//! Merge conflicts that somebody committed (D-050).

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::{Sandbox, assert_failure, assert_ok, assert_problem, check, run, write};
use serde_json::{Value, json};

const RECORD: &str = "docs/decisions/D-001-a.md";
const TABLE: &str = "version = 1\n[records]\n";
const CONFLICT: &str = "a\n<<<<<<< HEAD\nb\n=======\nc\n>>>>>>> other\nd\n";

fn record(status: &str, body: &str) -> String {
    format!("---\nid: D-001\ntitle: A\nstatus: {status}\n---\n\n{body}")
}

fn repo_with(sandbox: &Sandbox, files: &[(&str, &str)]) -> PathBuf {
    let repo = sandbox.repo("repo");
    for (path, text) in files {
        write(&repo, path, text);
    }
    repo
}

/// Each error with its kind, path and line.
#[track_caller]
fn errors(sandbox: &Sandbox, repo: &Path) -> Vec<(String, String, u64)> {
    let run = run(&mut sandbox.loadline(repo, &["check", "--json"]));
    let json: Value = serde_json::from_str(&run.stdout).unwrap();
    let all = json["findings"].as_array().unwrap().iter();
    let errors = all.filter(|own| own["severity"] == "error");
    let errors: Vec<_> = errors
        .map(|own| {
            let text = |name: &str| own[name].as_str().unwrap().to_owned();
            let line = own["line"].as_u64().unwrap_or_default();
            (text("kind"), text("path"), line)
        })
        .collect();
    assert_eq!(run.code, Some(i32::from(!errors.is_empty())), "{run:?}");
    errors
}

/// Those errors are one merge conflict in each of these files, on these lines.
#[track_caller]
fn assert_conflicts(files: &[(&str, &str)], expected: &[(&str, u64)]) {
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, files);
    let expected: Vec<_> = expected
        .iter()
        .map(|&(path, line)| ("merge-conflict".to_owned(), path.to_owned(), line))
        .collect();
    assert_eq!(errors(&sandbox, &repo), expected, "{files:?}");
}

/// Merges two versions of a file that began as a third, and commits what Git leaves, as
/// `git commit -a` does.
fn commit_conflict(sandbox: &Sandbox, repo: &Path, style: &str, path: &str, versions: [&str; 3]) {
    let [base, ours, theirs] = versions;
    sandbox.git(repo, &["config", "core.autocrlf", "false"]);
    write(repo, path, base);
    sandbox.commit(repo);
    sandbox.git(repo, &["checkout", "--quiet", "-b", "theirs"]);
    write(repo, path, theirs);
    sandbox.commit(repo);
    sandbox.git(repo, &["checkout", "--quiet", "-b", "ours", "HEAD~1"]);
    write(repo, path, ours);
    sandbox.commit(repo);
    let merge = sandbox
        .command("git", repo)
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
        .args(["-c", &format!("merge.conflictStyle={style}")])
        .args(["merge", "--quiet", "theirs"])
        .output()
        .unwrap();
    assert!(!merge.status.success(), "{merge:?}");
    sandbox.commit(repo);
}

/// Does what the message says: keeps our lines, and removes those that Git added.
fn settle(repo: &Path, path: &str) {
    let text = fs::read_to_string(repo.join(path)).unwrap();
    let mut is_ours = true;
    let mut settled = String::new();
    for line in text.split_inclusive('\n') {
        match line.get(..7) {
            Some("<<<<<<<" | ">>>>>>>") => is_ours = true,
            Some("|||||||" | "=======") => is_ours = false,
            _ if is_ours => settled.push_str(line),
            _ => {}
        }
    }
    assert_ne!(settled, text);
    write(repo, path, settled);
}

#[test]
fn what_git_leaves_is_an_error_until_it_is_settled() {
    let document = |own: &str| format!("# Rules\n\n1. a\n2. {own}\n3. c\n");
    let body = |own: &str| record("accepted", &format!("Use {own}.\n"));
    let versions = |text: &dyn Fn(&str) -> String| ["x", "y", "z"].map(text);
    for style in ["merge", "diff3", "zdiff3"] {
        for end in ["\n", "\r\n"] {
            for (path, config, versions, line) in [
                ("AGENTS.md", None, versions(&document), 4),
                (
                    "docs/plan.md",
                    Some("version = 1\n[limits]\n\"docs/plan.md\" = 5000\n"),
                    versions(&document),
                    4,
                ),
                (RECORD, None, versions(&body), 7),
                (RECORD, Some(TABLE), versions(&body), 7),
            ] {
                let sandbox = Sandbox::new();
                let repo = sandbox.repo("repo");
                if let Some(config) = config {
                    write(&repo, "loadline.toml", config);
                }
                let versions = versions.map(|own| own.replace('\n', end));
                let versions = versions.each_ref().map(String::as_str);
                commit_conflict(&sandbox, &repo, style, path, versions);
                let run = check(&sandbox, &repo);
                let place = format!("error: {path}:{line}: this line is from a merge conflict. ");
                assert_problem(&run, &[&place]);
                assert!(run.stdout.contains("\nfailed: 1 problem"), "{run:?}");
                settle(&repo, path);
                assert_eq!(fs::read(repo.join(path)).unwrap(), versions[1].as_bytes());
                assert_eq!(errors(&sandbox, &repo), [], "{style} {path}");
            }
        }
    }
}

/// There is one error for it, and not another about the YAML.
#[test]
fn in_the_frontmatter_it_is_named_as_a_conflict() {
    for style in ["merge", "diff3", "zdiff3"] {
        for config in [Some(TABLE), None] {
            let sandbox = Sandbox::new();
            let repo = sandbox.repo("repo");
            if let Some(config) = config {
                write(&repo, "loadline.toml", config);
            }
            let versions = ["open", "accepted", "withdrawn"].map(|own| record(own, "Text.\n"));
            let versions = versions.each_ref().map(String::as_str);
            commit_conflict(&sandbox, &repo, style, RECORD, versions);
            let run = check(&sandbox, &repo);
            let place = format!("error: {RECORD}:4: ");
            assert_problem(&run, &[&place, "merge conflict", "`|||||||`"]);
            assert!(run.stdout.contains("\nfailed: 1 problem"), "{run:?}");
            let kind = config.map_or("merge-conflict", |_| "record-invalid-frontmatter");
            let expected = [(kind.to_owned(), RECORD.to_owned(), 4)];
            assert_eq!(errors(&sandbox, &repo), expected);
            settle(&repo, RECORD);
            assert_eq!(errors(&sandbox, &repo), []);
        }
    }
}

#[test]
fn every_document_that_agents_rely_on_is_searched() {
    let limits = "version = 1\n[limits]\n\"docs/**\" = 5000\n";
    let binary = format!("{CONFLICT}\0");
    assert_conflicts(
        &[
            ("loadline.toml", limits),
            ("sub/deep/CLAUDE.md", CONFLICT),
            (".github/copilot-instructions.md", CONFLICT),
            ("docs/data.yml", CONFLICT),
            ("docs/binary", &binary),
            // Nobody has said that agents need these.
            ("other/notes.md", CONFLICT),
            ("src/main.rs", CONFLICT),
            // It names itself no record.
            ("docs/decisions/_template.md", "a"),
        ],
        &[
            (".github/copilot-instructions.md", 2),
            ("docs/data.yml", 2),
            ("sub/deep/CLAUDE.md", 2),
        ],
    );
}

/// An agent reads what an entry file imports as a part of it.
#[test]
fn what_an_entry_file_imports_is_searched_once() {
    let imported = record("accepted", CONFLICT);
    assert_conflicts(
        &[
            ("AGENTS.md", &format!("@docs/a.md @{RECORD} @docs/b.md\n")),
            ("CLAUDE.md", "@AGENTS.md @docs/a.md\n"),
            ("docs/a.md", CONFLICT),
            // Only mentioned by a file that no agent loads.
            ("docs/b.md", "`@docs/c.md`\n"),
            ("docs/c.md", CONFLICT),
            (RECORD, &imported),
        ],
        &[("docs/a.md", 2), (RECORD, 8)],
    );
    let broken = imported.replace("title", "<<<<<<< HEAD\ntitle");
    let sandbox = Sandbox::new();
    let files = [
        ("AGENTS.md", &*format!("@{RECORD}\n")),
        ("loadline.toml", TABLE),
        (RECORD, &broken),
    ];
    let repo = repo_with(&sandbox, &files);
    let kind = "record-invalid-frontmatter".to_owned();
    assert_eq!(
        errors(&sandbox, &repo),
        [(kind, RECORD.to_owned(), 3)],
        "one error is enough"
    );
}

#[cfg(unix)] // Windows needs a permission to create symlinks.
#[test]
fn a_file_with_two_names_has_one_error() {
    use std::os::unix::fs::symlink;
    let sandbox = Sandbox::new();
    let repo = repo_with(
        &sandbox,
        &[
            ("AGENTS.md", CONFLICT),
            ("ignored.md", CONFLICT),
            (".gitignore", "ignored.md\n"),
        ],
    );
    symlink("AGENTS.md", repo.join("CLAUDE.md")).unwrap();
    symlink("ignored.md", repo.join("GEMINI.md")).unwrap();
    // The file to change is the one that is named.
    let expected =
        ["AGENTS.md", "ignored.md"].map(|path| ("merge-conflict".to_owned(), path.to_owned(), 2));
    assert_eq!(errors(&sandbox, &repo), expected);
}

/// The same for a record that is a link to a file which an entry file imports.
#[cfg(unix)] // Windows needs a permission to create symlinks.
#[test]
fn a_record_that_links_to_an_imported_file_has_one_error() {
    let imported = record("accepted", CONFLICT);
    let broken = imported.replace("title", "<<<<<<< HEAD\ntitle");
    for (text, kind, path, line) in [
        (&imported, "merge-conflict", "docs/a.md", 8),
        (&broken, "record-invalid-frontmatter", RECORD, 3),
    ] {
        let sandbox = Sandbox::new();
        let files = [
            ("AGENTS.md", "@docs/a.md\n"),
            ("loadline.toml", TABLE),
            ("docs/a.md", text),
            ("docs/decisions/_template.md", "a"),
        ];
        let repo = repo_with(&sandbox, &files);
        std::os::unix::fs::symlink("../a.md", repo.join(RECORD)).unwrap();
        let expected = [(kind.to_owned(), path.to_owned(), line)];
        assert_eq!(errors(&sandbox, &repo), expected);
    }
}

#[test]
fn only_the_marks_of_git_count() {
    for (text, line) in [
        ("<<<<<<< HEAD", 1),
        ("<<<<<<<\n", 1),
        ("\u{feff}<<<<<<< HEAD\r\n", 1),
        ("a\r\n<<<<<<<\r\n", 2),
        // Somebody has removed only a part.
        ("a\n=======\nb\n>>>>>>> other\n", 4),
        ("a\n=======\nb\n>>>>>>>\n", 4),
        ("---\na: b\n<<<<<<< HEAD\n---\n", 3),
        ("```\n<<<<<<< HEAD\n```\n\n<<<<<<< HEAD\n", 5),
        // It goes through a code span, which is no way to show one.
        ("Run `a\n<<<<<<< HEAD\nb` now.\n=======\n", 2),
        ("<!--\n<<<<<<< HEAD\n-->\n", 2),
    ] {
        assert_conflicts(&[("AGENTS.md", text)], &[("AGENTS.md", line)]);
    }
    for text in [
        "Title\n=======\n\nText\n",
        ">>>>>>> a quote in quotes\n",
        ">>>>>>> a quote\n\nTitle\n=======\n",
        "<<<<<<<< HEAD\n",
        "<<<<<<<HEAD\n",
        "<<<<<< HEAD\n",
        " <<<<<<< HEAD\n",
        "a <<<<<<< HEAD\n",
        "Title\n=======\n\n>>>>>>>> eight\n",
        "```\n<<<<<<< HEAD\na\n=======\nb\n>>>>>>> other\n```\n",
        "~~~ text\r\n<<<<<<< HEAD\r\na\r\n=======\r\nb\r\n>>>>>>> other\r\n~~~\r\n",
        "```\n=======\n```\n\n>>>>>>> a quote\n",
        "    <<<<<<< HEAD\n",
        "Start with `<<<<<<<`.\n",
    ] {
        assert_conflicts(&[("AGENTS.md", text)], &[]);
    }
    // Where there is no Markdown, nothing is code.
    let config = "version = 1\n[limits]\n\"a.txt\" = 10\n";
    let text = "```\n<<<<<<< HEAD\n```\n";
    assert_conflicts(
        &[("loadline.toml", config), ("a.txt", text)],
        &[("a.txt", 2)],
    );
}

/// The message says how to show what a conflict looks like.
#[test]
fn an_example_passes_as_the_message_says() {
    let sandbox = Sandbox::new();
    let example = "<<<<<<< HEAD\na\n=======\nb\n>>>>>>> other\n";
    let repo = repo_with(&sandbox, &[("AGENTS.md", example)]);
    let message = "AGENTS.md:1: this line is from a merge conflict.";
    let next_step = "Keep the right lines, and remove those that start with `<<<<<<<`, `|||||||`, \
                     `=======` and `>>>>>>>`. The file may have more than one conflict. If this one \
                     is only an example, put a line ``` before and after it.";
    let json = run(&mut sandbox.loadline(&repo, &["check", "--json"]));
    let json: Value = serde_json::from_str(&json.stdout).unwrap();
    assert_eq!(json["status"], "failed");
    assert_eq!(
        json["findings"],
        json!([{
            "severity": "error",
            "kind": "merge-conflict",
            "path": "AGENTS.md",
            "line": 1,
            "message": message,
            "next_step": next_step,
        }])
    );
    let run = check(&sandbox, &repo);
    let expected = format!(
        "error: {message} {next_step}\nfailed: 1 problem, within the limit: AGENTS.md 10 tokens\n"
    );
    assert_eq!(run.stdout, expected);
    write(&repo, "AGENTS.md", format!("```\n{example}```\n"));
    assert_ok(
        &check(&sandbox, &repo),
        "ok: AGENTS.md 12 tokens (limit 4,000, estimated)",
    );
}

/// It is no TOML, and would otherwise be called a mistake in a limit.
#[test]
fn in_the_config_it_is_named_too() {
    let sandbox = Sandbox::new();
    let config = "version = 1\n<<<<<<< HEAD\n[records]\n||||||| 1\n=======\n[limits]\n>>>>>>> x\n";
    let repo = repo_with(&sandbox, &[("loadline.toml", config)]);
    let expected = "loadline.toml:2: this is a merge conflict. Keep the right lines, and remove";
    assert_failure(&check(&sandbox, &repo), &[expected, "`|||||||`"]);
}

/// It is an error with and without the `[records]` table, but of two kinds.
#[test]
fn the_steps_of_init_name_it_once() {
    let in_frontmatter = "---\nid: D-001\n<<<<<<< HEAD\ntitle: A\n=======\ntitle: B\n>>>>>>> other\n\
                          status: accepted\n---\n\nText.\n";
    let at_the_start = format!(
        "<<<<<<< HEAD\n{}=======\n{}>>>>>>> other\n",
        record("accepted", "a\n"),
        record("accepted", "b\n")
    );
    for (text, line) in [(in_frontmatter, 3), (&*at_the_start, 1)] {
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, &[(RECORD, text)]);
        let run = run(&mut sandbox.loadline(&repo, &["init"]));
        assert_eq!(run.code, Some(0), "{run:?}");
        assert_eq!(run.stdout.matches(RECORD).count(), 1, "{run:?}");
        let place = format!("     error: {RECORD}:{line}: ");
        assert!(run.stdout.contains(&place), "{run:?}");
        // The steps, to the letter.
        settle(&repo, RECORD);
        let config = fs::read_to_string(repo.join("loadline.toml")).unwrap();
        write(&repo, "loadline.toml", config + "\n[records]\n");
        assert_eq!(errors(&sandbox, &repo), []);
    }
}
