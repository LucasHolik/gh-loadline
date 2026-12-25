//! What `loadline renumber` changes and lists, in temporary repositories.

mod common;

use std::fs;
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::process::Command;
use std::process::Stdio;

use common::{Run, Sandbox, assert_failure, check, run, write};

const TABLE: &str = "version = 1\n[records]\n";
const FIRST: &str = "docs/decisions/D-002-first.md";
const SECOND: &str = "docs/decisions/D-002-second.md";
const MOVED: &str = "docs/decisions/D-003-second.md";

fn renumber(sandbox: &Sandbox, folder: &Path, file: &str) -> Run {
    run(&mut sandbox.loadline(folder, &["renumber", file]))
}

fn decision(id: &str, more: &str) -> String {
    format!("---\nid: {id}\ntitle: Old\nstatus: open\n{more}---\n\nWhy.\n")
}

/// A repository in which two records have the ID D-002, with these files too. It
/// ends with everything committed.
fn repo_with(sandbox: &Sandbox, files: &[(&str, &str)]) -> PathBuf {
    let repo = sandbox.repo("repo");
    write(&repo, "loadline.toml", TABLE);
    write(&repo, FIRST, decision("D-002", ""));
    write(&repo, SECOND, decision("D-002", ""));
    for (path, text) in files {
        write(&repo, path, text);
    }
    sandbox.commit(&repo);
    repo
}

/// What Git sees as changed, which must be nothing if a command refused.
fn changes(sandbox: &Sandbox, repo: &Path) -> String {
    sandbox.git(repo, &["status", "--porcelain", "--untracked-files=all"])
}

#[track_caller]
fn assert_refused(sandbox: &Sandbox, folder: &Path, file: &str, expected: &[&str]) {
    let repo = sandbox.path("repo");
    let before = changes(sandbox, &repo);
    let run = renumber(sandbox, folder, file);
    assert_failure(&run, expected);
    assert_eq!(run.stderr.lines().count(), 1, "{run:?}");
    assert_eq!(changes(sandbox, &repo), before, "{run:?}");
}

#[track_caller]
fn assert_done(run: &Run, stdout: &str) {
    assert_eq!((run.code, run.stderr.as_str()), (Some(0), ""), "{run:#?}");
    assert_eq!(run.stdout.trim_end(), stdout.trim_end(), "{run:#?}");
}

#[test]
fn a_record_gets_the_next_id_and_name() {
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, &[]);
    assert_eq!(check(&sandbox, &repo).code, Some(1));
    let run = renumber(&sandbox, &repo, SECOND);
    let expected = format!("{SECOND} is now {MOVED}\n\nNothing cites D-002.");
    assert_done(&run, &expected);
    let text = fs::read_to_string(repo.join(MOVED)).unwrap();
    assert_eq!(text, decision("D-003", ""));
    assert!(!repo.join(SECOND).exists());
    let first = fs::read_to_string(repo.join(FIRST)).unwrap();
    assert_eq!(first, decision("D-002", ""));
    assert_eq!(check(&sandbox, &repo).code, Some(0));
    // Nothing is staged.
    let expected = format!("D {SECOND}\n?? {MOVED}");
    assert_eq!(changes(&sandbox, &repo).trim(), expected);
    // Once is enough.
    let expected = [
        "is the only record with the ID D-003",
        "Nothing was changed.",
    ];
    assert_refused(&sandbox, &repo, MOVED, &expected);
}

/// The branch with the other record may not be merged yet.
#[test]
fn the_next_id_is_above_that_of_other_branches() {
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, &[]);
    sandbox.git(&repo, &["checkout", "--quiet", "-b", "other"]);
    write(&repo, "docs/decisions/D-007-a.md", decision("D-007", ""));
    sandbox.commit(&repo);
    sandbox.git(&repo, &["checkout", "--quiet", "-"]);
    let run = renumber(&sandbox, &repo, SECOND);
    assert!(
        run.stdout.contains("docs/decisions/D-008-second.md\n"),
        "{run:?}"
    );
}

/// There is no new file to delete here, so nothing is said about that.
#[test]
fn an_id_that_follows_a_mention_is_explained() {
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, &[("a.md", "Boeing D-737")]);
    let run = renumber(&sandbox, &repo, SECOND);
    assert!(run.stdout.contains("D-738-second.md"), "{run:?}");
    let expected = "note: the ID follows D-737, which a.md:1 mentions, although no record has it. \
                    That is probably an entry of a log, and then there is nothing to do.\n";
    assert_eq!(run.stderr, expected);
}

/// Not even if it is in the file that has another name now.
#[test]
fn a_mention_that_fails_the_check_is_not_called_fine() {
    for path in ["AGENTS.md", SECOND] {
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, &[]);
        let text = decision("D-002", "") + "See D-737.\n";
        write(&repo, path, if path == SECOND { &*text } else { "D-737" });
        let run = renumber(&sandbox, &repo, SECOND);
        assert!(run.stdout.contains("D-738-second.md"), "{run:?}");
        let expected = "although no record has it. `loadline check` already failed because of \
                        that. Run it to see what to do.\n";
        assert!(run.stderr.ends_with(expected), "{run:?}");
    }
}

#[test]
fn every_other_byte_stays() {
    for (id, expected) in [
        ("D-002", "D-003"),
        ("'D-002'   # mine", "'D-003'   # mine"),
        ("\"D-002\"", "\"D-003\""),
    ] {
        let text = |id: &str| {
            let text = format!(
                "\u{feff}---\r\n# ü D-002\r\ntitle: \"é: D-002\"\r\nid:  {id}\r\nstatus: open\r\n\
                 ---\r\nid: D-002\n"
            );
            [text.as_bytes(), b"\xff\xfe \xc3"].concat()
        };
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, &[]);
        write(&repo, SECOND, text(id));
        let run = renumber(&sandbox, &repo, SECOND);
        assert_eq!(run.code, Some(0), "{run:?}");
        assert!(
            fs::read(repo.join(MOVED)).unwrap() == text(expected),
            "{id}"
        );
    }
}

#[cfg(unix)]
#[test]
fn the_file_keeps_its_permissions() {
    use std::os::unix::fs::PermissionsExt;

    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, &[]);
    fs::set_permissions(repo.join(SECOND), fs::Permissions::from_mode(0o750)).unwrap();
    assert_eq!(renumber(&sandbox, &repo, SECOND).code, Some(0));
    let mode = repo.join(MOVED).metadata().unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o750);
}

#[test]
fn the_rest_of_the_name_and_the_folder_stay() {
    for (name, expected) in [
        ("old/D-002.md", "old/D-003.md"),
        ("D-002_x y.md", "D-003-x y.md"),
        ("D-2-x.md", "D-003-x.md"),
        ("D-002-D-002.md", "D-003-D-002.md"),
        // Without an ID, all of it is the rest.
        ("sessions.md", "D-003-sessions.md"),
        ("2024-x.md", "D-003-2024-x.md"),
    ] {
        let sandbox = Sandbox::new();
        let path = format!("docs/decisions/{name}");
        let repo = repo_with(&sandbox, &[(&path, &decision("D-002", ""))]);
        fs::remove_file(repo.join(SECOND)).unwrap();
        let run = renumber(&sandbox, &repo, &path);
        assert_eq!(run.code, Some(0), "{run:?}");
        assert!(
            repo.join("docs/decisions").join(expected).is_file(),
            "{run:?}"
        );
        assert!(!repo.join(path).exists());
    }
}

#[test]
fn places_that_mention_the_record_are_listed_and_not_changed() {
    let sandbox = Sandbox::new();
    let files = [
        (
            "a.md",
            "See D-002 and [the second](docs/decisions/D-002-second.md).\n\
             \n\
             [r]\n\
             `D-002` is only code, and `D-0021` another.\n\
             `docs/decisions/D-002-second.md`\n\
             [D-002](docs/decisions/%44-002-second.md)\n\
             \n\
             [r]: docs/decisions/D-002-second.md\n\
             [D-002](docs/decisions/D-002-first.md) and D-002-first.md\n\
             https://example.com/other/D-002-second.md\n",
        ),
        (
            "src/a.rs",
            "// D-002, D-002\n// see D-002-second.md\n// D-001\n",
        ),
        // It does not say which one, but its own text does.
        (FIRST, &decision("D-002", "").replace("Why", "D-002 is me")),
        (
            SECOND,
            &decision("D-002", "").replace("Why.", "I am D-002, [here](D-002-second.md)."),
        ),
        (
            "docs/bugs/B-001-a.md",
            &decision("B-001", "").replace("Why", "D-002"),
        ),
    ];
    let repo = repo_with(&sandbox, &files);
    let run = renumber(&sandbox, &repo, SECOND);
    assert_done(
        &run,
        "docs/decisions/D-002-second.md is now docs/decisions/D-003-second.md\n\
         \n\
         These lead to the old name, where there is nothing now. Change them:\n  \
         a.md:1\n  \
         a.md:5\n  \
         a.md:6\n  \
         a.md:8\n  \
         docs/decisions/D-003-second.md:7\n  \
         src/a.rs:2\n\
         \n\
         These cite D-002, which another record still has. Change those that mean this one to \
         D-003:\n  \
         a.md:1\n  \
         a.md:10\n  \
         docs/bugs/B-001-a.md:7\n  \
         docs/decisions/D-003-second.md:7\n  \
         src/a.rs:1\n",
    );
    for (path, text) in files {
        if path != SECOND {
            assert_eq!(fs::read_to_string(repo.join(path)).unwrap(), text);
        }
    }
}

#[test]
fn a_long_list_is_cut_with_a_command_that_shows_the_rest() {
    let sandbox = Sandbox::new();
    let text = "D-002\n\n".repeat(45);
    let repo = repo_with(&sandbox, &[("a.md", &text)]);
    let run = renumber(&sandbox, &repo, SECOND);
    assert_eq!(run.stdout.matches("\n  a.md:").count(), 30, "{run:?}");
    let expected = "\n  and 15 more places. `git grep --untracked -nF D-002` shows all\n";
    assert!(run.stdout.ends_with(expected), "{run:#?}");
    let shown = sandbox.git(&repo, &["grep", "--untracked", "-nF", "D-002"]);
    assert_eq!(
        shown
            .lines()
            .filter(|line| line.starts_with("a.md:"))
            .count(),
        45
    );
}

#[test]
fn what_check_finds_from_then_on_is_said_once() {
    let sandbox = Sandbox::new();
    let third = decision("D-001", "supersedes: D-002\n");
    let files = [
        ("a.md", "[x](docs/decisions/D-002-second.md)\n"),
        ("CLAUDE.md", "@docs/decisions/D-002-second.md\n"),
        ("docs/decisions/D-001-a.md", third.as_str()),
    ];
    let repo = repo_with(&sandbox, &files);
    // The second is the one that was superseded.
    let text = decision("D-002", "").replace("open", "superseded");
    write(&repo, SECOND, text);
    let run = renumber(&sandbox, &repo, SECOND);
    assert_eq!(run.code, Some(0), "{run:?}");
    assert!(run.stdout.contains("\n  a.md:1\n"), "{run:#?}");
    for expected in [
        "now finds what it did not find before:\n",
        "the status of D-002 is `open`, but D-001 supersedes it",
        "CLAUDE.md imports @docs/decisions/D-002-second.md, which is not counted",
    ] {
        assert!(run.stderr.contains(expected), "{run:#?}");
    }
    // The link is in the list already.
    assert!(!run.stderr.contains("a.md:1"), "{run:#?}");
}

#[test]
fn a_record_that_cannot_be_read_may_have_the_id_too() {
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, &[]);
    write(&repo, FIRST, "---\nid: D-002\ntitle: a: b\n---\n");
    let run = renumber(&sandbox, &repo, SECOND);
    assert!(run.stdout.contains(MOVED), "{run:?}");
}

#[test]
fn what_cannot_be_renumbered_is_refused() {
    let sandbox = Sandbox::new();
    let files = [
        ("docs/decisions/D-001-a.md", decision("D-001", "")),
        ("docs/decisions/D-004-a.md", decision("D-002", "")),
        ("docs/decisions/D-005-a.md", "---\nid: [\n---\n".to_owned()),
        ("docs/decisions/notes.md", "# Notes\n".to_owned()),
        ("a.md", "D-002".to_owned()),
        (".gitignore", "ignored.md".to_owned()),
        ("ignored.md", decision("D-002", "")),
    ];
    let files = files.each_ref().map(|(path, text)| (*path, text.as_str()));
    let repo = repo_with(&sandbox, &files);
    for (file, expected) in [
        (
            "docs/decisions/D-001-a.md",
            &[
                "is the only record with the ID D-001",
                "Nothing was changed.",
            ][..],
        ),
        // The name may be what is right.
        (
            "docs/decisions/D-004-a.md",
            &["starts with D-004, but its `id` is D-002"],
        ),
        (
            "docs/decisions/D-005-a.md",
            &["until it can be read as a record", ":2:"],
        ),
        (
            "docs/decisions/notes.md",
            &["is not a record", "docs/decisions"],
        ),
        ("a.md", &["a.md is not a record"]),
        ("docs/decisions", &["docs/decisions is not a record"]),
        (".", &[". is not a record"]),
        ("ignored.md", &["Git does not list ignored.md"]),
        ("gone.md", &["gone.md does not exist"]),
        ("..", &[".. is not in this repository"]),
        (
            "D-002",
            &[
                "D-002 is an ID, but",
                "D-002-first.md, docs/decisions/D-002-second.md and",
            ],
        ),
    ] {
        assert_refused(&sandbox, &repo, file, expected);
    }
}

#[test]
fn a_path_is_taken_from_the_current_folder() {
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, &[]);
    let folder = repo.join("docs");
    assert_refused(&sandbox, &folder, SECOND, &["does not exist"]);
    let run = renumber(&sandbox, &folder, "decisions/D-002-second.md");
    assert!(
        run.stdout
            .starts_with(&format!("{SECOND} is now {MOVED}\n")),
        "{run:?}"
    );
}

/// A crash can leave both files. The command then finishes the job, in that it
/// says what is wrong rather than losing either.
#[test]
fn a_file_with_the_new_name_is_never_overwritten() {
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, &[]);
    // Ignored files count, so the next ID is above it.
    write(&repo, ".gitignore", "D-003-second.md\n");
    write(&repo, MOVED, "mine");
    let run = renumber(&sandbox, &repo, SECOND);
    assert!(run.stdout.contains("D-004-second.md"), "{run:?}");
    assert_eq!(fs::read_to_string(repo.join(MOVED)).unwrap(), "mine");
}

#[test]
fn a_read_only_file_is_refused() {
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, &[]);
    let permissions = fs::metadata(repo.join(SECOND)).unwrap().permissions();
    let mut read_only = permissions.clone();
    read_only.set_readonly(true);
    fs::set_permissions(repo.join(SECOND), read_only).unwrap();
    assert_refused(
        &sandbox,
        &repo,
        SECOND,
        &["is read-only", "Nothing was changed."],
    );
    fs::set_permissions(repo.join(SECOND), permissions).unwrap();
}

#[cfg(unix)]
mod symlinks {
    use super::*;
    use std::os::unix::fs::symlink;

    /// The record is the file, and the link to it leads nowhere from then on.
    #[test]
    fn a_link_to_the_record_is_listed_and_can_name_it() {
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, &[]);
        symlink(SECOND, repo.join("latest.md")).unwrap();
        let run = renumber(&sandbox, &repo, "latest.md");
        assert!(
            run.stdout
                .starts_with(&format!("{SECOND} is now {MOVED}\n")),
            "{run:#?}"
        );
        assert!(
            run.stdout.contains("\n  latest.md, which is a symlink\n"),
            "{run:#?}"
        );
        let link = fs::read_link(repo.join("latest.md")).unwrap();
        assert_eq!(link, Path::new(SECOND));
    }

    #[test]
    fn a_folder_that_is_a_symlink_is_never_written_to() {
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, &[]);
        fs::create_dir(repo.join("real")).unwrap();
        fs::rename(repo.join("docs/decisions"), repo.join("real/decisions")).unwrap();
        symlink("../real/decisions", repo.join("docs/decisions")).unwrap();
        for file in [SECOND, "real/decisions/D-002-second.md"] {
            let run = renumber(&sandbox, &repo, file);
            assert_eq!(run.code, Some(2), "{run:?}");
            assert!(repo.join(SECOND).is_file());
            assert_eq!(
                fs::read_dir(repo.join("real/decisions")).unwrap().count(),
                2
            );
        }
    }

    /// The new file is written in full before the old one goes.
    #[test]
    fn a_disk_that_is_full_loses_nothing() {
        let sandbox = Sandbox::new();
        let repo = repo_with(&sandbox, &[]);
        let long = decision("D-002", "") + &"x ".repeat(3000);
        write(&repo, SECOND, &long);
        let before = changes(&sandbox, &repo);
        let script = "trap '' XFSZ; ulimit -f 2; exec \"$@\"";
        let mut command: Command = sandbox.command("sh", &repo);
        let binary = env!("CARGO_BIN_EXE_loadline");
        command.args(["-c", script, "sh", binary, "renumber", SECOND]);
        let run = run(&mut command);
        assert_failure(
            &run,
            &[
                "D-003-second.md could not be created",
                "Nothing was changed.",
            ],
        );
        assert_eq!(changes(&sandbox, &repo), before);
        assert_eq!(fs::read_to_string(repo.join(SECOND)).unwrap(), long);
    }
}

/// Whoever sees only an error runs the command again.
#[test]
fn a_result_that_cannot_be_printed_is_not_lost() {
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, &[("a.rs", "// D-002")]);
    let mut command = sandbox.loadline(&repo, &["renumber", SECOND]);
    let command = command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut running = command.spawn().unwrap();
    // Nobody reads it.
    drop(running.stdout.take());
    let run = Run::from(running.wait_with_output().unwrap());
    let moved = format!("It is:\n{SECOND} is now {MOVED}\n");
    let expected = [
        "error: the change was made, so do not run this again",
        &moved,
        "\n  a.rs:1\n",
    ];
    assert_failure(&run, &expected);
    assert!(repo.join(MOVED).is_file());
}

/// Whatever could not be searched may cite the record too.
#[test]
fn files_that_are_not_searched_are_said() {
    let sandbox = Sandbox::new();
    let repo = repo_with(&sandbox, &[("src/a.md", "D-002"), ("big.txt", "")]);
    let folders = ["sparse-checkout", "set", "docs"];
    sandbox.git(&repo, &folders);
    write(&repo, "big.txt", "x ".repeat(6 << 20));
    let run = renumber(&sandbox, &repo, SECOND);
    assert!(run.stdout.contains(MOVED), "{run:?}");
    for expected in [
        "warning: 1 file could not be searched for the old ID: big.txt.",
        "note: a sparse checkout left out 1 file, where the old ID was not searched for.",
    ] {
        assert!(run.stderr.contains(expected), "{run:?}");
    }
}

/// E-018, E-083.
#[test]
fn no_program_named_in_the_config_is_run() {
    let sandbox = Sandbox::new();
    let repo = repo_with(
        &sandbox,
        &[(".gitattributes", "* filter=evil\n"), ("a.md", "x")],
    );
    let settings = [
        "core.fsmonitor",
        "filter.evil.clean",
        "filter.evil.process",
        "core.pager",
    ];
    for name in settings {
        sandbox.git(&repo, &["config", name, "touch ../ran #"]);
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
    let run = renumber(&sandbox, &repo, SECOND);
    assert!(run.stdout.contains(MOVED), "{run:?}");
    assert!(!ran.exists(), "{run:?}");
}
