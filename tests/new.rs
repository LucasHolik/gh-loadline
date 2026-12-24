//! What `loadline new` writes, in temporary repositories.

mod common;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use common::{Run, Sandbox, assert_failure, check, run, write};

/// A config that asks for records to be checked.
const TABLE: &str = "version = 1\n[records]\n";

fn new(sandbox: &Sandbox, folder: &Path, args: &[&str]) -> Run {
    run(&mut sandbox.loadline(folder, &[&["new"], args].concat()))
}

/// A repository with a config and these files, of which none is committed.
fn repo_with(sandbox: &Sandbox, files: &[(&str, &str)]) -> PathBuf {
    let repo = sandbox.repo("repo");
    write(&repo, "loadline.toml", TABLE);
    for (path, text) in files {
        write(&repo, path, text);
    }
    repo
}

fn decision(id: &str, status: &str, more: &str) -> String {
    format!("---\nid: {id}\ntitle: Old\nstatus: {status}\n{more}---\n\nWhy.\n")
}

/// Asserts that a record was written, with nothing to say about it, and gives its
/// path.
#[track_caller]
fn created(run: &Run) -> String {
    assert_eq!(run.stderr, "", "{run:?}");
    created_with_notes(run)
}

/// The same, whatever was said. Scripts rely on there being one line on stdout.
#[track_caller]
fn created_with_notes(run: &Run) -> String {
    assert_eq!(run.code, Some(0), "{run:?}");
    let path = run.stdout.strip_suffix('\n').unwrap();
    assert!(!path.contains('\n') && !path.is_empty(), "{run:?}");
    path.to_owned()
}

#[track_caller]
fn assert_says(run: &Run, expected: &[&str]) {
    created_with_notes(run);
    for text in expected {
        assert!(run.stderr.contains(text), "{text:?} is not in {run:#?}");
    }
}

#[track_caller]
fn assert_check_passes(sandbox: &Sandbox, repo: &Path) {
    let run = check(sandbox, repo);
    assert_eq!(run.code, Some(0), "{run:#?}");
    assert!(!run.stdout.contains("warning: "), "{run:#?}");
}

/// Every file below a folder with its contents, but for those of Git.
fn snapshot(folder: &Path) -> HashMap<PathBuf, Vec<u8>> {
    let mut found = HashMap::new();
    let mut folders = vec![folder.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let kind = path.symlink_metadata().unwrap().file_type();
            if kind.is_dir() {
                found.insert(path.clone(), Vec::new());
                if !path.ends_with(".git") {
                    folders.push(path);
                }
            } else if kind.is_file() {
                found.insert(path.clone(), fs::read(&path).unwrap());
            } else {
                found.insert(path.clone(), b"link".to_vec());
            }
        }
    }
    found
}

/// Asserts that a command fails with each of these in its error, and that nothing
/// anywhere has changed.
#[track_caller]
fn assert_refused(sandbox: &Sandbox, folder: &Path, args: &[&str], expected: &[&str]) {
    let before = snapshot(&sandbox.path(""));
    let run = new(sandbox, folder, args);
    assert_failure(&run, expected);
    assert_eq!(run.stderr.lines().count(), 1, "{run:?}");
    assert!(snapshot(&sandbox.path("")) == before, "{run:?}");
}

/// The titles of all records by their IDs, as another command reads them.
fn titles(sandbox: &Sandbox, repo: &Path) -> HashMap<String, String> {
    let args = ["context", ".", "--all", "--json", "--limit=1000000"];
    let run = run(&mut sandbox.loadline(repo, &args));
    let json: serde_json::Value = serde_json::from_str(&run.stdout).unwrap();
    let records = json["records"].as_array().unwrap().iter();
    let text = |value: &serde_json::Value| value.as_str().unwrap().to_owned();
    records
        .map(|own| (text(&own["id"]), text(&own["title"])))
        .collect()
}

#[test]
fn a_record_has_every_field_that_was_given() {
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, &[("src/auth/a.rs", ""), (".github/x.yml", "")]);
    let args = [
        "decision",
        "Keep sessions in cookies",
        "--path",
        "src/auth/**",
        "--path=.github/x.yml",
        "--path=src/auth/**",
        "--status",
        "accepted",
    ];
    // The date may change while this runs.
    let text = |date: &str| {
        format!(
            "---\nid: D-001\ntitle: Keep sessions in cookies\nstatus: accepted\ndate: {date}\n\
             paths:\n  - src/auth/**\n  - \".github/x.yml\"\n---\n\n\
             <!-- Why this was chosen, and what was ruled out. -->\n"
        )
    };
    let path = created(&new(&sandbox, &repo, &args));
    assert_eq!(path, "docs/decisions/D-001-keep-sessions-in-cookies.md");
    let found = fs::read_to_string(repo.join(path)).unwrap();
    let date = found.lines().find_map(|line| line.strip_prefix("date: "));
    assert_eq!(found, text(date.unwrap()));
    assert_check_passes(&sandbox, &repo);
    // Nothing is staged, and nothing else was left behind.
    let status = sandbox.git(&repo, &["status", "--short", "--untracked-files=all"]);
    let files: HashSet<_> = status.lines().collect();
    let expected = [
        "?? .github/x.yml",
        "?? docs/decisions/D-001-keep-sessions-in-cookies.md",
        "?? loadline.toml",
        "?? src/auth/a.rs",
    ];
    assert_eq!(files, HashSet::from(expected));
}

#[test]
fn every_type_has_its_own_ids_folder_and_first_status() {
    let sandbox = Sandbox::new();
    let config = "[records.adr]\nprefix = \"ADR\"\nfolder = \"docs/a b\"\nactive = [\"yes\", \"no\"]\n\
                  retired = [\"superseded\"]\n";
    let repo = repo_with(&sandbox, &[]);
    write(&repo, "loadline.toml", format!("{TABLE}{config}"));
    for (name, path, status) in [
        ("decision", "docs/decisions/D-001-x.md", "open"),
        ("bug", "docs/bugs/B-001-x.md", "open"),
        ("edge-case", "docs/edge-cases/E-001-x.md", "open"),
        ("adr", "docs/a b/ADR-001-x.md", "\"yes\""),
        ("bug", "docs/bugs/B-002-x.md", "open"),
    ] {
        assert_eq!(created(&new(&sandbox, &repo, &[name, "x"])), path);
        let text = fs::read_to_string(repo.join(path)).unwrap();
        assert!(text.contains(&format!("\nstatus: {status}\n")), "{text}");
    }
    assert_check_passes(&sandbox, &repo);
}

/// D-027. The command is of use before anyone has a config.
#[test]
fn no_config_and_no_commit_are_needed() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let path = created(&new(&sandbox, &repo, &["decision", "x"]));
    assert_eq!(path, "docs/decisions/D-001-x.md");
    let next = new(&sandbox, &repo, &["decision", "y", "--supersedes", "D-001"]);
    assert_eq!(created(&next), "docs/decisions/D-002-y.md");
    let old = fs::read_to_string(repo.join(path)).unwrap();
    assert!(old.contains("\nstatus: superseded\n"), "{old}");
    // An old and a new line of the note that `check` gives do not count as new.
    assert_eq!(check(&sandbox, &repo).code, Some(0));
}

mod titles {
    use super::*;

    /// E-070, E-071.
    #[test]
    fn any_title_is_read_back_as_it_was_given() {
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, &[]);
        let long = "é".repeat(200);
        let titles = [
            "Use a: b",
            "ends with a colon:",
            "Fix #12",
            "Fix#12",
            "#12",
            "it's",
            "say \"hi\"",
            "it's \"both\" \\ and \\n",
            "'quoted'",
            "\"quoted\"",
            "@name",
            "*bold*",
            "- item",
            "? key",
            "! x",
            "& x",
            "% x",
            "` x",
            "| x",
            "> x",
            "[WIP] x",
            "{a: b}",
            "]",
            ", x",
            "~",
            "true",
            "No",
            "null",
            "2024",
            "1e3",
            "0x1F",
            "12:30:45",
            "2026-12-24",
            "---",
            "...",
            "--- x",
            "=",
            "<<",
            "🚢",
            "日本語: テスト",
            "Zoë",
            "a\u{a0}b",
            "C:\\new\\table",
            "..\\..\\etc/passwd",
            "CON",
            "a  b",
            &long,
        ];
        let mut expected = HashMap::new();
        for (index, title) in titles.iter().enumerate() {
            // The option goes first, because a title may look like one too.
            let run = new(&sandbox, &repo, &["--path=**", "decision", "--", title]);
            let path = created_with_notes(&run);
            let id = path.strip_prefix("docs/decisions/").unwrap();
            let id = id.split('-').take(2).collect::<Vec<_>>().join("-");
            let id = id.trim_end_matches(".md").to_owned();
            assert_eq!(id, format!("D-{:03}", index + 1), "{title:?}: {run:?}");
            expected.insert(id, (*title).to_owned());
        }
        assert_eq!(super::titles(&sandbox, &repo), expected);
        assert_check_passes(&sandbox, &repo);
    }

    #[test]
    fn a_title_becomes_one_line_without_spaces_around_it() {
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, &[]);
        let title = "  a\r\n  b\n\n\tc: d ";
        let path = created(&new(&sandbox, &repo, &["bug", title, "--path=**"]));
        assert_eq!(path, "docs/bugs/B-001-a-b-c-d.md");
        let expected = HashMap::from([("B-001".to_owned(), "a b c: d".to_owned())]);
        assert_eq!(super::titles(&sandbox, &repo), expected);
    }

    #[test]
    fn a_title_that_cannot_be_one_is_refused() {
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, &[]);
        let long = "a".repeat(10_000);
        for (title, expected) in [
            ("", "the title is empty"),
            (" \n\t ", "the title is empty"),
            ("a\x1b[31mb", r"the character \u{1b}"),
            ("a\u{202e}b", r"the character \u{202e}"),
            ("a\u{200f}", r"the character \u{200f}"),
            (&long, "has 10,000 characters, and the most is 200"),
        ] {
            assert_refused(&sandbox, &repo, &["decision", title], &[expected]);
        }
    }
}

mod ids {
    use super::*;

    /// The path of a new decision in a repository with these files.
    #[track_caller]
    fn next(files: &[(&str, &str)]) -> Run {
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, files);
        new(&sandbox, &repo, &["decision", "x"])
    }

    #[test]
    fn it_is_above_that_of_every_file_that_may_be_a_record() {
        let good = decision("D-012", "open", "");
        for (path, text) in [
            ("docs/decisions/D-012-a.md", good.as_str()),
            ("docs/decisions/old/deep/D-012-a.md", &good),
            // Only the field has the ID.
            ("docs/decisions/a.md", &good),
            // Not readable, but the name or a field says enough.
            ("docs/decisions/D-012-a.md", "---\nid: [\n---\n"),
            (
                "docs/decisions/a.md",
                "---\nid: D-012\ntitle: a: b\nstatus: open\n---\n",
            ),
            ("docs/decisions/D-012-a.md", "<<<<<<< HEAD\n---\n"),
            // Perhaps not a record, and perhaps not Markdown.
            ("docs/decisions/D-012-a.md", "# Notes"),
            ("docs/decisions/D-012-a.txt", ""),
            ("docs/decisions/D-12-a.md", ""),
        ] {
            let run = next(&[(path, text)]);
            let path = created_with_notes(&run);
            assert_eq!(path, "docs/decisions/D-013-x.md", "{text:?}");
        }
    }

    #[test]
    fn it_has_as_many_digits_as_the_one_before() {
        for (last, expected) in [
            ("D-0012", "D-0013"),
            ("D-099", "D-100"),
            ("D-999", "D-1000"),
            ("D-20261224", "D-20261225"),
        ] {
            let path = format!("docs/decisions/{last}-a.md");
            let run = next(&[(&path, &decision(last, "open", ""))]);
            assert_eq!(created(&run), format!("docs/decisions/{expected}-x.md"));
        }
    }

    #[test]
    fn a_number_that_is_too_high_is_an_error() {
        for number in [
            "18446744073709551615",
            "18446744073709551616",
            &"9".repeat(60),
        ] {
            let sandbox = Sandbox::new();
            let id = format!("D-{number}");
            let path = format!("docs/decisions/{id}-a.md");
            let repo = repo_with(&sandbox, &[(&path, &decision(&id, "open", ""))]);
            let expected = [&format!("no ID after {id}"), "`prefix`"];
            assert_refused(&sandbox, &repo, &["decision", "x"], &expected);
        }
        // Very many zeros are not many digits to write.
        let id = format!("D-{}7", "0".repeat(60_000));
        let run = next(&[("docs/decisions/a.md", &decision(&id, "open", ""))]);
        assert_eq!(
            created_with_notes(&run),
            format!("docs/decisions/D-{:020}-x.md", 8)
        );
    }

    /// E-082. Whatever cites an entry of the log would lead to the new record.
    #[test]
    fn it_is_above_what_a_log_mentions() {
        for text in [
            "x\n### D-031. Title\n",
            "x\n- **D-031. Title.** See D-004.\n",
            "x\nSee D-031, not D-020.\n",
            // Here code is what gives the entry its name.
            "x\n### `D-031`: Title\n",
            "x\n[D-031](old/D-031-x.md)\n",
        ] {
            let run = next(&[("docs/decisions.md", text)]);
            assert_eq!(created_with_notes(&run), "docs/decisions/D-032-x.md");
            assert_says(
                &run,
                &["note: the ID follows D-031, which docs/decisions.md:2 mentions"],
            );
        }
        // Nothing to say if a record is higher.
        let run = next(&[
            ("docs/decisions.md", "D-031"),
            ("docs/decisions/D-031-a.md", &decision("D-031", "open", "")),
        ]);
        assert_eq!(created(&run), "docs/decisions/D-032-x.md");
    }

    #[test]
    fn text_that_does_not_mean_a_record_is_not_followed() {
        for (path, text) in [
            ("a.md", "`D-031` and\n\n```\nD-032\n### D-033\n```\n"),
            ("a.md", "<!-- `D-031` -->"),
            ("a.md", "https://example.com/browse/D-031"),
            ("a.md", "[D-031](https://example.com/D-031)"),
            // Another prefix.
            ("a.md", "XD-031 E-031"),
            ("a.md", "D-031\0"),
            ("docs/decisions/_template.md", "Such as `D-031`"),
        ] {
            let run = next(&[(path, text)]);
            assert_eq!(created(&run), "docs/decisions/D-001-x.md", "{text}");
        }
    }

    /// It has too many digits to be the last of a series that people count.
    #[test]
    fn a_date_that_looks_like_an_id_is_not_followed() {
        let run = next(&[("a.md", "D-20261224")]);
        assert_eq!(created_with_notes(&run), "docs/decisions/D-001-x.md");
        // With a first decision, the date looks like a citation of one.
        assert_says(&run, &["now finds", "a.md:1: this cites D-20261224"]);
        // Code may have such text for many reasons.
        let run = next(&[("a.rs", "// D-031")]);
        assert_eq!(created_with_notes(&run), "docs/decisions/D-001-x.md");
    }

    /// Otherwise `// See D-001` would now seem to mean the new record.
    #[test]
    fn an_id_that_only_code_mentions_is_passed_over() {
        let run = next(&[("a.rs", "// D-002\n// D-001, D-004"), ("b.rs", "D-001")]);
        assert_eq!(created_with_notes(&run), "docs/decisions/D-003-x.md");
        assert_says(
            &run,
            &["note: passed over D-001 (a.rs:2) and D-002 (a.rs:1)"],
        );
    }

    #[test]
    fn files_that_git_ignores_or_that_are_gone_count_too() {
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, &[(".gitignore", "*-secret.md\n")]);
        write(&repo, "docs/decisions/D-004-secret.md", "");
        let path = created(&new(&sandbox, &repo, &["decision", "x"]));
        assert_eq!(path, "docs/decisions/D-005-x.md");
        write(&repo, "docs/decisions/D-008-a.md", "");
        sandbox.git(&repo, &["add", "."]);
        fs::remove_file(repo.join("docs/decisions/D-008-a.md")).unwrap();
        let path = created(&new(&sandbox, &repo, &["decision", "x"]));
        assert_eq!(path, "docs/decisions/D-009-x.md");
    }

    #[test]
    fn records_that_a_sparse_checkout_left_out_count_too() {
        let sandbox = Sandbox::new();
        let old = decision("D-007", "open", "");
        let files = [
            ("docs/decisions/D-007-a.md", old.as_str()),
            ("docs/decisions/_template.md", "Own text."),
        ];
        let repo = repo_with(&sandbox, &files);
        sandbox.commit(&repo);
        sandbox.git(&repo, &["sparse-checkout", "set", "src"]);
        assert!(!repo.join("docs").exists());
        let run = new(&sandbox, &repo, &["decision", "x"]);
        assert_eq!(created_with_notes(&run), "docs/decisions/D-008-x.md");
        assert_says(
            &run,
            &[
                "docs/decisions/_template.md was not used, because a sparse checkout left it out",
                "note: a sparse checkout left out 2 Markdown files.",
            ],
        );
        assert_refused(
            &sandbox,
            &repo,
            &["decision", "x", "--supersedes=D-007"],
            &[
                "D-007 cannot be superseded",
                "left out by a sparse checkout",
            ],
        );
    }

    #[test]
    fn a_file_that_cannot_be_searched_is_named() {
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, &[]);
        write(&repo, "log.md", "x ".repeat(6 << 20));
        let run = new(&sandbox, &repo, &["decision", "x"]);
        assert_says(&run, &["warning: 1 file could not be searched", "log.md"]);
    }

    /// Two agents may run the command at the same moment. There is no lock, but at
    /// least one of any two with the same ID must notice.
    #[test]
    fn commands_at_the_same_moment_notice_each_other() {
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, &[]);
        let start = |index: usize| {
            let title = format!("title {}", ["a", "b", "c", "d", "e", "f"][index]);
            let mut command = sandbox.loadline(&repo, &["new", "decision", &title]);
            let command = command.stdout(Stdio::piped()).stderr(Stdio::piped());
            command.spawn().unwrap()
        };
        let running: Vec<_> = (0..6).map(start).collect();
        let runs = running
            .into_iter()
            .map(|own| own.wait_with_output().unwrap());
        let mut by_id: HashMap<String, Vec<Run>> = HashMap::new();
        for run in runs.map(Run::from) {
            let path = created_with_notes(&run);
            let id = path["docs/decisions/".len()..][..5].to_owned();
            by_id.entry(id).or_default().push(run);
        }
        for (id, runs) in by_id {
            let has_noticed = |run: &&Run| {
                let own = run.stdout.trim();
                run.stderr.contains(&format!("the ID {id} too"))
                    && run.stderr.contains(&format!("`loadline renumber {own}`"))
            };
            let noticed = runs.iter().filter(has_noticed).count();
            assert!(noticed + 1 >= runs.len(), "{id}: {runs:#?}");
        }
    }
}

mod branches {
    use super::*;

    /// Commits a decision on a new branch from the current commit, and goes back.
    fn commit_on(sandbox: &Sandbox, repo: &Path, branch: &str, path: &str) {
        let current = sandbox.git(repo, &["symbolic-ref", "--short", "HEAD"]);
        sandbox.git(repo, &["checkout", "--quiet", "-b", branch]);
        let id = path.rsplit('/').next().unwrap()[..5].to_owned();
        write(repo, path, decision(&id, "open", ""));
        sandbox.commit(repo);
        sandbox.git(repo, &["checkout", "--quiet", &current]);
    }

    fn repo_with_commit(sandbox: &Sandbox) -> PathBuf {
        let repo = repo_with(sandbox, &[]);
        sandbox.commit(&repo);
        repo
    }

    #[test]
    fn two_branches_do_not_get_the_same_id() {
        let sandbox = Sandbox::new();
        let repo = repo_with_commit(&sandbox);
        commit_on(&sandbox, &repo, "one/a", "docs/decisions/D-004-a.md");
        commit_on(&sandbox, &repo, "two", "docs/decisions/below/D-006-a.md");
        // In another folder, or no folder at all.
        commit_on(&sandbox, &repo, "three", "docs/D-009-a.md");
        commit_on(&sandbox, &repo, "four", "docs/bugs/B-009-a.md");
        let path = created(&new(&sandbox, &repo, &["decision", "x"]));
        assert_eq!(path, "docs/decisions/D-007-x.md");
        let path = created(&new(&sandbox, &repo, &["bug", "x"]));
        assert_eq!(path, "docs/bugs/B-010-x.md");
    }

    #[test]
    fn remote_tracking_branches_and_linked_worktrees_count() {
        let sandbox = Sandbox::new();
        let origin = repo_with_commit(&sandbox);
        commit_on(&sandbox, &origin, "theirs", "docs/decisions/D-004-a.md");
        sandbox.git(&origin, &["clone", "--quiet", ".", "../clone"]);
        let clone = sandbox.path("clone");
        // Not fetched, so not known.
        commit_on(&sandbox, &origin, "later", "docs/decisions/D-008-a.md");
        sandbox.git(&clone, &["worktree", "add", "--quiet", "../linked"]);
        let linked = sandbox.path("linked");
        let path = created(&new(&sandbox, &linked, &["decision", "x"]));
        assert_eq!(path, "docs/decisions/D-005-x.md");
        assert!(linked.join(&path).is_file());
        assert!(!clone.join(&path).exists());
        sandbox.commit(&linked);
        let path = created(&new(&sandbox, &clone, &["decision", "y"]));
        assert_eq!(path, "docs/decisions/D-006-y.md");
    }

    #[test]
    fn a_detached_head_counts() {
        let sandbox = Sandbox::new();
        let repo = repo_with_commit(&sandbox);
        sandbox.git(&repo, &["checkout", "--quiet", "--detach"]);
        write(&repo, "docs/decisions/D-004-a.md", "");
        sandbox.commit(&repo);
        sandbox.git(&repo, &["rm", "--quiet", "docs/decisions/D-004-a.md"]);
        let path = created(&new(&sandbox, &repo, &["decision", "x"]));
        assert_eq!(path, "docs/decisions/D-005-x.md");
    }

    #[test]
    fn a_repository_may_use_longer_hashes() {
        let sandbox = Sandbox::new();
        let repo = sandbox.path("repo");
        fs::create_dir(&repo).unwrap();
        sandbox.git(&repo, &["init", "--quiet", "--object-format=sha256"]);
        write(&repo, "a.md", "");
        sandbox.commit(&repo);
        commit_on(&sandbox, &repo, "other", "docs/decisions/D-004-a.md");
        let path = created(&new(&sandbox, &repo, &["decision", "x"]));
        assert_eq!(path, "docs/decisions/D-005-x.md");
    }

    #[test]
    fn a_branch_that_cannot_be_read_is_named_and_the_others_count() {
        let sandbox = Sandbox::new();
        let repo = repo_with_commit(&sandbox);
        commit_on(&sandbox, &repo, "broken", "docs/decisions/D-004-a.md");
        commit_on(&sandbox, &repo, "whole", "docs/decisions/D-006-a.md");
        let tree = sandbox.git(&repo, &["rev-parse", "broken:docs"]);
        let (folder, file) = tree.split_at(2);
        let object = repo.join(".git/objects").join(folder).join(file);
        // Windows removes no read-only file, but renames one.
        fs::rename(object, sandbox.path("object")).unwrap();
        write(&repo, ".git/refs/heads/junk", "junk\n");
        let run = new(&sandbox, &repo, &["decision", "x"]);
        assert_eq!(created_with_notes(&run), "docs/decisions/D-007-x.md");
        assert_says(
            &run,
            &[
                "warning: Git could not read the files of broken,",
                "Git said while listing the branches",
                "refs/heads/junk",
            ],
        );
    }

    /// A clone without the folders of other branches. Getting them would run what
    /// the config names (E-018), so the branches are named, however many.
    #[test]
    fn nothing_is_fetched_in_a_partial_clone() {
        let sandbox = Sandbox::new();
        let origin = repo_with_commit(&sandbox);
        commit_on(&sandbox, &origin, "one", "docs/decisions/D-004-a.md");
        commit_on(&sandbox, &origin, "two", "docs/decisions/D-006-a.md");
        sandbox.git(&origin, &["config", "uploadpack.allowFilter", "true"]);
        let from = ["--no-local", "--filter=tree:0", ".", "../partial"];
        sandbox.git(&origin, &[&["clone", "--quiet"], &from[..]].concat());
        let repo = sandbox.path("partial");
        let get_one = ["ls-tree", "-r", "origin/one"];
        sandbox.git(
            &repo,
            &["config", "remote.origin.uploadpack", "touch ../ran; false"],
        );
        let ran = sandbox.path("ran");
        sandbox
            .command("git", &repo)
            .args(get_one)
            .output()
            .unwrap();
        assert!(ran.exists());
        fs::remove_file(&ran).unwrap();

        let run = new(&sandbox, &repo, &["decision", "x"]);
        assert!(!ran.exists(), "{run:?}");
        assert_eq!(created_with_notes(&run), "docs/decisions/D-001-x.md");
        assert_says(
            &run,
            &["could not read the files of origin/one and origin/two,"],
        );

        // The advice works.
        sandbox.git(&repo, &["config", "--unset", "remote.origin.uploadpack"]);
        sandbox.git(&repo, &get_one);
        let run = new(&sandbox, &repo, &["decision", "x"]);
        assert_eq!(created_with_notes(&run), "docs/decisions/D-005-x.md");
        assert_says(&run, &["could not read the files of origin/two,"]);
    }

    #[test]
    fn hundreds_of_branches_are_searched_quickly() {
        let sandbox = Sandbox::new();
        let repo = repo_with_commit(&sandbox);
        let mut script = String::new();
        for number in 0..600 {
            script += &format!(
                "commit refs/heads/a-branch-with-a-long-name-{number}\n\
                 committer T <t@example.com> 1700000000 +0000\ndata 0\n\
                 M 100644 inline docs/decisions/D-{:03}-a.md\ndata 0\n",
                number + 1
            );
        }
        write(&sandbox.path(""), "script", script);
        let input = fs::File::open(sandbox.path("script")).unwrap();
        let mut import = sandbox.command("git", &repo);
        let imported = import
            .args(["fast-import", "--quiet"])
            .stdin(input)
            .status();
        assert!(imported.unwrap().success());
        let started = Instant::now();
        let path = created(&new(&sandbox, &repo, &["decision", "x"]));
        assert_eq!(path, "docs/decisions/D-601-x.md");
        assert!(started.elapsed() < Duration::from_secs(30));
    }
}

/// E-018, E-083. Every way to make Git run a program that these commands could meet.
#[test]
fn no_program_named_in_the_config_is_run() {
    let sandbox = Sandbox::new();
    let repo = repo_with(
        &sandbox,
        &[("a.md", "x"), (".gitattributes", "* filter=evil\n")],
    );
    write(
        &repo,
        "docs/decisions/D-001-a.md",
        decision("D-001", "accepted", ""),
    );
    sandbox.commit(&repo);
    let touch = "touch ../ran #";
    for name in [
        "core.fsmonitor",
        "core.pager",
        "core.sshCommand",
        "filter.evil.clean",
        "filter.evil.smudge",
        "filter.evil.process",
        "diff.external",
        "credential.helper",
    ] {
        sandbox.git(&repo, &["config", name, touch]);
    }
    // Without this, the test would pass if Git had never used the settings.
    write(&repo, "a.md", "y");
    sandbox
        .command("git", &repo)
        .arg("status")
        .output()
        .unwrap();
    let ran = sandbox.path("ran");
    assert!(ran.exists());
    fs::remove_file(&ran).unwrap();
    let run = new(&sandbox, &repo, &["decision", "x", "--supersedes=D-001"]);
    assert_eq!(created(&run), "docs/decisions/D-002-x.md");
    assert!(!ran.exists(), "{run:?}");
}

#[test]
fn a_type_or_status_that_does_not_exist_is_refused_with_those_that_do() {
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, &[]);
    for (args, expected) in [
        (
            &["decisions", "x"][..],
            &["`decisions`", "Did you mean `decision`?", "`edge-case`"][..],
        ),
        (&["\x1b[31m", "x"], &[r"`\u{1b}[31m`", "The types are"]),
        (
            &["bug", "x", "--status=fixd"],
            &[
                "`fixd`",
                "Did you mean `fixed`?",
                "`open`, `fixed`, `wontfix`",
            ],
        ),
        (
            &["decision", "x", "--status=superseded"],
            &["a new record cannot be `superseded`"],
        ),
    ] {
        assert_refused(&sandbox, &repo, args, expected);
    }
}

mod supersedes {
    use super::*;

    /// Only the value changes, whatever is around it.
    #[test]
    fn every_other_byte_of_the_old_record_stays() {
        for (status, expected) in [
            ("accepted", "superseded"),
            ("accepted # since May", "superseded # since May"),
            ("'accepted'  ", "'superseded'  "),
            ("\"accepted\" # x", "\"superseded\" # x"),
            ("\n  accepted", "\n  superseded"),
            ("|-\n  accepted", "superseded"),
        ] {
            for (mark, line_end) in [("", "\n"), ("\u{feff}", "\r\n")] {
                let text = |status: &str| {
                    let text = format!(
                        "{mark}---\nid: D-001\n# ü 🚢\ntitle:   'é: x'\nstatus: {status}\nowner: \
                         {{name: 日本, status: accepted}}\n---\n\nstatus: accepted\n"
                    );
                    let text = text.replace('\n', line_end);
                    [text.as_bytes(), b"\xff\xfe no UTF-8 \xc3"].concat()
                };
                let sandbox = Sandbox::new();
                let repo = repo_with(&sandbox, &[]);
                let path = "docs/decisions/D-001-a.md";
                write(&repo, path, text(status));
                let run = new(&sandbox, &repo, &["decision", "x", "--supersedes=D-001"]);
                let new_path = created(&run);
                let found = fs::read(repo.join(path)).unwrap();
                assert!(
                    found == text(expected),
                    "{status:?}: {}",
                    String::from_utf8_lossy(&found)
                );
                let new = fs::read_to_string(repo.join(new_path)).unwrap();
                assert!(new.contains("\nstatus: accepted\n"), "{new}");
                assert!(new.contains("\nsupersedes:\n  - D-001\n---\n"), "{new}");
                assert_check_passes(&sandbox, &repo);
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn the_old_file_keeps_its_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let sandbox = Sandbox::new();
        let path = "docs/decisions/D-001-a.md";
        let repo = repo_with(&sandbox, &[(path, &decision("D-001", "open", ""))]);
        fs::set_permissions(repo.join(path), fs::Permissions::from_mode(0o640)).unwrap();
        created(&new(
            &sandbox,
            &repo,
            &["decision", "x", "--supersedes=D-001"],
        ));
        let mode = repo.join(path).metadata().unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o640);
    }

    #[test]
    fn several_can_be_replaced_at_once() {
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, &[]);
        for id in ["D-001", "D-002", "D-003"] {
            let path = format!("docs/decisions/{id}.md");
            write(&repo, path, decision(id, "open", ""));
        }
        let ids = ["--supersedes=D-003", "--supersedes", "D-001"];
        let args = [&["decision", "x"], &ids[..], &["--supersedes=D-003"]].concat();
        let path = created(&new(&sandbox, &repo, &args));
        let text = fs::read_to_string(repo.join(path)).unwrap();
        assert!(
            text.contains("supersedes:\n  - D-003\n  - D-001\n---"),
            "{text}"
        );
        assert_check_passes(&sandbox, &repo);
    }

    #[test]
    fn a_record_that_cannot_be_superseded_is_refused() {
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, &[]);
        let good = decision("D-001", "open", "");
        for (name, text) in [
            ("D-001-a", good.clone()),
            ("D-002-a", good.replace("D-001", "D-002")),
            ("D-002-b", good.replace("D-001", "D-002")),
            ("D-006-a", good.replace("D-001", "D-006")),
            ("D-006-b", "# In the format of another tool".to_owned()),
            ("D-003-a", "---\nid: D-003\ntitle: a: b\n---\n".to_owned()),
            ("D-004-a", decision("D-004", "superseded", "")),
            ("D-005-a", decision("D-005", "open", "supersedes: D-004\n")),
        ] {
            write(&repo, format!("docs/decisions/{name}.md"), text);
        }
        let bug = decision("B-001", "open", "");
        write(&repo, "docs/bugs/B-001.md", bug);
        for (args, expected) in [
            (&["D-009"][..], &["no record has the ID D-009"][..]),
            (
                &["d-1"],
                &["no record has the ID d-1", "Did you mean D-001?"],
            ),
            (
                &["D-002"],
                &[
                    "D-002-a.md and docs/decisions/D-002-b.md have the ID",
                    "renumber",
                ],
            ),
            (
                &["D-006"],
                &["D-006-a.md and docs/decisions/D-006-b.md have"],
            ),
            (&["D-003"], &["D-003-a.md:3", "has a colon in it"]),
            (&["D-004"], &["D-004 is superseded already, by D-005"]),
            (&["B-001"], &["the type `bug` has no status `superseded`"]),
            (
                &["D-001", "--status=open"],
                &["`open` is not an active status"],
            ),
            (&["D-001", "--status=withdrawn"], &["`accepted`"]),
        ] {
            let args = [&["decision", "x", "--supersedes"], args].concat();
            assert_refused(&sandbox, &repo, &args, expected);
        }
        assert_refused(
            &sandbox,
            &repo,
            &["bug", "x", "--supersedes=B-001"],
            &["the type `bug` has no status `superseded`"],
        );
    }

    #[test]
    fn a_superseded_record_without_a_successor_gets_one() {
        let sandbox = Sandbox::new();
        let path = "docs/decisions/D-001-a.md";
        let old = decision("D-001", "superseded", "");
        let repo = repo_with(&sandbox, &[(path, &old)]);
        let run = new(&sandbox, &repo, &["decision", "x", "--supersedes=D-001"]);
        assert_says(&run, &["note: D-001 was superseded already"]);
        assert_eq!(fs::read_to_string(repo.join(path)).unwrap(), old);
        assert_check_passes(&sandbox, &repo);
    }

    #[test]
    fn what_cites_the_old_record_now_is_said() {
        let sandbox = Sandbox::new();
        let files = [
            ("docs/decisions/D-001-a.md", &*decision("D-001", "open", "")),
            ("a.rs", "// D-001"),
            // This was wrong before, so it is not news.
            ("b.rs", "// D-900"),
        ];
        let repo = repo_with(&sandbox, &files);
        let run = new(&sandbox, &repo, &["decision", "x", "--supersedes=D-001"]);
        assert_says(
            &run,
            &[
                "now finds what it did not find before:\nwarning: a.rs:1: this cites D-001, which D-002 replaced.",
            ],
        );
        assert!(!run.stderr.contains("D-900"), "{run:?}");
    }
}

mod templates {
    use super::*;

    const PATH: &str = "docs/decisions/_template.md";

    /// The text of a new record after its frontmatter, and all of it.
    fn with_template(template: &str) -> (String, String) {
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, &[(PATH, template)]);
        let path = created(&new(&sandbox, &repo, &["decision", "x"]));
        let text = fs::read_to_string(repo.join(path)).unwrap();
        let fence = text.match_indices("\n---").next().unwrap().0;
        let body = text[fence + 4..].to_owned();
        assert_check_passes(&sandbox, &repo);
        (body, text)
    }

    #[test]
    fn a_template_replaces_the_text() {
        for (template, body) in [
            ("## Why\n\n---\nx", "\n\n## Why\n\n---\nx\n"),
            (
                "---\nid: D-000\nowner: me\n---\n\n\n## Why\n",
                "\n\n## Why\n",
            ),
            ("\u{feff}## Why", "\n\n## Why\n"),
            ("", "\n"),
            ("---\nid: D-000\n---\n", "\n"),
        ] {
            let (found, text) = with_template(template);
            assert_eq!(found, body, "{template:?}");
            assert!(!text.contains("owner"), "{text}");
        }
    }

    #[test]
    fn a_template_decides_the_line_endings() {
        let (_, text) = with_template("---\r\nx: y\r\n---\r\n## Why\r\n\r\nMixed\nx");
        assert_eq!(text.matches('\n').count(), text.matches("\r\n").count());
        assert!(
            text.ends_with("---\r\n\r\n## Why\r\n\r\nMixed\r\nx\r\n"),
            "{text:?}"
        );
    }

    #[test]
    fn a_template_that_cannot_be_used_is_an_error() {
        for (template, expected) in [
            (&b"---\nx: y\n"[..], "its frontmatter never ends"),
            (b"\xff\xfe#", "not valid UTF-8"),
        ] {
            let sandbox = Sandbox::new();
            let repo = repo_with(&sandbox, &[]);
            write(&repo, PATH, template);
            assert_refused(&sandbox, &repo, &["decision", "x"], &[PATH, expected]);
        }
    }

    #[test]
    fn what_is_wrong_in_a_template_is_said() {
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, &[(PATH, "[a](gone.md)\n")]);
        let run = new(&sandbox, &repo, &["decision", "x"]);
        assert_says(&run, &["D-001-x.md:8: the link to gone.md is broken"]);
        assert_eq!(check(&sandbox, &repo).code, Some(1));
    }
}

mod paths {
    use super::*;

    fn repo(sandbox: &Sandbox) -> PathBuf {
        let files = [("web/src/a.ts", ""), ("web/src/b.ts", ""), ("top.md", "")];
        repo_with(sandbox, &files)
    }

    #[test]
    fn a_pattern_with_a_mistake_is_refused_with_what_was_meant() {
        let sandbox = Sandbox::new();
        let repo = repo(&sandbox);
        let web = repo.join("web");
        let full = web.join("src/a.ts").display().to_string();
        for (folder, pattern, expected) in [
            (&repo, r"web\src\a.ts", "Did you mean \"web/src/a.ts\"?"),
            (&repo, r"web\src\*.ts", "Did you mean \"web/src/*.ts\"?"),
            (&repo, "./web/src/a.ts", "Did you mean \"web/src/a.ts\"?"),
            (&web, "./src/a.ts", "Did you mean \"web/src/a.ts\"?"),
            (&web, "./src/*.ts", "Did you mean \"web/src/*.ts\"?"),
            (&web, "../top.md", "Did you mean \"top.md\"?"),
            (&web, "src/", "Did you mean \"web/src/**\"?"),
            (&web, &full, "Did you mean \"web/src/a.ts\"?"),
            (&repo, "./gone.md", "Remove the `./`."),
            (&repo, "{a,b}.md", "has a brace"),
            (&repo, "", "is an empty path"),
            (
                &repo,
                "web/src",
                "is a folder, and only files count. Write \"web/src/**\"",
            ),
        ] {
            let option = format!("--path={pattern}");
            assert_refused(&sandbox, folder, &["bug", "x", &option], &[expected]);
        }
    }

    #[test]
    fn a_pattern_that_matches_nothing_yet_is_a_warning() {
        let sandbox = Sandbox::new();
        let repo = repo(&sandbox);
        let run = new(
            &sandbox,
            &repo.join("web"),
            &["bug", "x", "--path=src/a.ts"],
        );
        assert_says(
            &run,
            &[
                "warning: no file matches \"src/a.ts\" yet. Until one does, `loadline check` fails. \
                 If you meant \"web/src/a.ts\", correct it in docs/bugs/B-001-x.md.",
            ],
        );
        // Once is enough.
        assert_eq!(run.stderr.lines().count(), 1, "{run:?}");
        assert_eq!(check(&sandbox, &repo).code, Some(1));
        write(&repo, "src/a.ts", "");
        assert_check_passes(&sandbox, &repo);
    }
}

#[test]
fn a_subfolder_gives_the_same_result() {
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, &[("web/a.ts", "")]);
    let path = created(&new(&sandbox, &repo.join("web"), &["bug", "x"]));
    assert_eq!(path, "docs/bugs/B-001-x.md");
    assert!(repo.join(path).is_file());
}

#[test]
fn it_is_said_if_git_ignores_the_new_record() {
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, &[(".gitignore", "docs/bugs/\n")]);
    let run = new(&sandbox, &repo, &["bug", "x"]);
    assert_says(&run, &["warning: Git ignores docs/bugs/B-001-x.md"]);
    let run = new(&sandbox, &repo, &["bug", "y"]);
    assert_eq!(created_with_notes(&run), "docs/bugs/B-002-y.md");
}

/// Nothing may be written through a symlink, out of the repository, or where it
/// belongs to Git or to another repository.
mod places {
    use super::*;

    fn with_folder(sandbox: &Sandbox, folder: &str) -> PathBuf {
        let repo = repo_with(sandbox, &[]);
        let config = format!("{TABLE}[records.decision]\nfolder = \"{folder}\"\n");
        write(&repo, "loadline.toml", config);
        repo
    }

    const ARGS: [&str; 2] = ["decision", "x"];

    #[cfg(unix)]
    #[test]
    fn a_symlink_in_the_path_is_never_followed() {
        use std::os::unix::fs::symlink;

        for (folder, link, target) in [
            ("docs/decisions", "docs/decisions", "../real"),
            ("docs/decisions", "docs", "real"),
            ("docs/decisions", "docs/decisions", "../../outside"),
            ("docs/decisions", "docs/decisions", "gone"),
            ("docs/decisions", "docs", "../outside"),
        ] {
            let sandbox = Sandbox::new();
            let repo = with_folder(&sandbox, folder);
            for real in [sandbox.path("outside"), repo.join("real")] {
                fs::create_dir_all(real.join("decisions")).unwrap();
            }
            fs::create_dir_all(repo.join(link).parent().unwrap()).unwrap();
            symlink(target, repo.join(link)).unwrap();
            let expected = format!("is in {link}, which is a symlink");
            assert_refused(&sandbox, &repo, &ARGS, &[&expected, "Nothing was changed."]);
        }
    }

    /// E-008. Git for Windows may check a symlink out as a file with its target.
    #[test]
    fn a_symlink_checked_out_as_a_file_is_not_followed_either() {
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, &[("target", "../real"), ("real/a.md", "")]);
        let object = sandbox.git(&repo, &["hash-object", "-w", "target"]);
        let entry = format!("120000,{object},docs/decisions");
        sandbox.git(&repo, &["update-index", "--add", "--cacheinfo", &entry]);
        write(&repo, "docs/decisions", "../real");
        let expected = "is in docs/decisions, which is a symlink";
        assert_refused(&sandbox, &repo, &ARGS, &[expected]);
    }

    #[test]
    fn a_folder_that_is_not_ours_is_refused() {
        let sandbox = Sandbox::new();
        let repo = with_folder(&sandbox, ".git/decisions");
        let expected = ".git/decisions/D-001-x.md is not a path that Loadline may write to";
        assert_refused(&sandbox, &repo, &ARGS, &[expected]);

        for how in ["nested", "ignored", "bare", "file"] {
            let sandbox = Sandbox::new();
            let repo = with_folder(&sandbox, "sub/decisions");
            let expected = match how {
                "nested" | "ignored" => {
                    if how == "ignored" {
                        // Git does not say that this one is there.
                        write(&repo, ".gitignore", "sub\n");
                    }
                    fs::create_dir(repo.join("sub")).unwrap();
                    sandbox.git(&repo.join("sub"), &["init", "--quiet"]);
                    "is in sub, which is a submodule, another repository"
                }
                "bare" => {
                    sandbox.git(&repo, &["init", "--quiet", "--bare", "sub"]);
                    "is in sub, which is a submodule, another repository"
                }
                _ => {
                    write(&repo, "sub", "");
                    "needs a folder at sub, but that is a file"
                }
            };
            assert_refused(&sandbox, &repo, &ARGS, &[expected]);
        }
    }

    /// It is only an empty folder until somebody checks it out.
    #[test]
    fn a_submodule_that_is_not_checked_out_is_refused() {
        let sandbox = Sandbox::new();
        let repo = with_folder(&sandbox, "sub/decisions");
        sandbox.commit(&repo);
        let commit = sandbox.git(&repo, &["rev-parse", "HEAD"]);
        let entry = format!("160000,{commit},sub");
        sandbox.git(&repo, &["update-index", "--add", "--cacheinfo", &entry]);
        fs::create_dir(repo.join("sub")).unwrap();
        assert_refused(&sandbox, &repo, &ARGS, &["is in sub, which is a submodule"]);
    }
}

/// If one of several changes cannot be made, none is.
mod failures {
    use super::*;

    const OLD: &str = "docs/decisions/D-001-a.md";

    /// Root can write to it all the same, so this must not rely on being stopped.
    #[test]
    fn a_read_only_file_is_not_changed() {
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, &[(OLD, &decision("D-001", "open", ""))]);
        let permissions = fs::metadata(repo.join(OLD)).unwrap().permissions();
        let mut read_only = permissions.clone();
        read_only.set_readonly(true);
        fs::set_permissions(repo.join(OLD), read_only).unwrap();
        let args = ["decision", "x", "--supersedes=D-001"];
        let expected = [OLD, "is read-only", "Nothing was changed."];
        assert_refused(&sandbox, &repo, &args, &expected);
        // Windows cannot remove the folder otherwise.
        fs::set_permissions(repo.join(OLD), permissions).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_without_permission_is_an_error() {
        use std::os::unix::fs::PermissionsExt;

        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, &[(OLD, &decision("D-001", "open", ""))]);
        let folder = repo.join("docs/decisions");
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
        let is_root = fs::write(folder.join("probe"), "").is_ok();
        if is_root {
            eprintln!("skipped, because permissions do not stop root from writing");
        } else {
            let args = ["decision", "x", "--supersedes=D-001"];
            let expected = ["D-002-x.md could not be created", "Nothing was changed."];
            assert_refused(&sandbox, &repo, &args, &expected);
        }
        // One that nobody can list may have a file with any ID.
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o333)).unwrap();
        if !is_root {
            let run = new(&sandbox, &repo, &["decision", "x"]);
            assert_says(&run, &["warning: docs/decisions cannot be looked at"]);
        }
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// Runs the command where no file may have more than 1 KiB, as if the disk were
    /// full half way through a longer one.
    #[cfg(unix)]
    fn with_a_full_disk(sandbox: &Sandbox, repo: &Path, args: &[&str]) -> Run {
        let script = "trap '' XFSZ; ulimit -f 2; exec \"$@\"";
        let mut command = sandbox.command("sh", repo);
        command.args(["-c", script, "sh", env!("CARGO_BIN_EXE_loadline"), "new"]);
        run(command.args(args))
    }

    #[cfg(unix)]
    #[test]
    fn a_file_that_is_only_half_written_is_removed() {
        let long = "x".repeat(10_000);
        let template = ("docs/decisions/_template.md", long.as_str());
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, &[template]);
        let before = snapshot(&repo);
        let run = with_a_full_disk(&sandbox, &repo, &["decision", "x"]);
        assert_failure(
            &run,
            &["D-001-x.md could not be created", "Nothing was changed."],
        );
        assert!(snapshot(&repo) == before, "{run:?}");
    }

    #[cfg(unix)]
    #[test]
    fn a_change_that_fails_undoes_those_before_it() {
        let long = "x".repeat(10_000);
        let old = decision("B-001", "open", "") + &long;
        let config = format!("{TABLE}limit = 9000\n[records.bug]\nretired = [\"superseded\"]\n");
        let sandbox = Sandbox::new();
        let small = decision("B-002", "open", "");
        let files = [
            ("docs/bugs/B-001-a.md", old.as_str()),
            ("docs/bugs/B-002-a.md", small.as_str()),
        ];
        let repo = repo_with(&sandbox, &files);
        write(&repo, "loadline.toml", config);
        let before = snapshot(&repo);
        // The new file, its folder and the shorter old file are written first.
        let args = ["decision", "x", "--supersedes=B-002", "--supersedes=B-001"];
        let run = with_a_full_disk(&sandbox, &repo, &args);
        assert_failure(
            &run,
            &["B-001-a.md could not be changed", "Nothing was changed."],
        );
        assert!(snapshot(&repo) == before, "{run:?}");
        assert!(!repo.join("docs/decisions").exists());
        // Without the limit on size, it works.
        created(&new(&sandbox, &repo, &args));
        assert_check_passes(&sandbox, &repo);
    }
}

#[test]
fn the_help_shows_examples_and_exit_codes() {
    let sandbox = Sandbox::new();
    for (command, expected) in [
        (
            "new",
            ["--supersedes <ID>", "--path <PATTERN>", "Exit codes: 0"],
        ),
        (
            "renumber",
            ["<FILE>", "loadline renumber docs/", "Exit codes: 0"],
        ),
    ] {
        let run = run(&mut sandbox.loadline(&sandbox.path(""), &[command, "--help"]));
        assert_eq!(run.code, Some(0));
        for text in expected {
            assert!(run.stdout.contains(text), "{text:?} is not in {run:#?}");
        }
    }
}
