//! `loadline check` in temporary repositories.

mod common;

use std::fs;
use std::path::Path;

use common::{Run, Sandbox, run};

fn check(sandbox: &Sandbox, folder: &Path) -> Run {
    run(&mut sandbox.loadline(folder, &["check"]))
}

/// Asserts that the report is exactly this one line, with nothing on stderr.
#[track_caller]
fn assert_ok(run: &Run, line: &str) {
    assert_eq!(run.stdout, format!("{line}\n"));
    assert_eq!(run.stderr, "");
    assert_eq!(run.code, Some(0));
}

/// Asserts that the check failed, and that its first line names each of these.
#[track_caller]
fn assert_problem(run: &Run, expected: &[&str]) {
    let first = run.stdout.lines().next().unwrap_or_default();
    for text in expected {
        assert!(first.contains(text), "{text:?} is not in {first:?}");
    }
    assert_eq!(run.stderr, "");
    assert_eq!(run.code, Some(1));
}

/// Asserts that nothing was reported, and that the error has each of these.
#[track_caller]
fn assert_failure(run: &Run, expected: &[&str]) {
    for text in expected {
        assert!(run.stderr.contains(text), "{text:?} is not in {run:?}");
    }
    assert!(run.stderr.starts_with("error: "), "{run:?}");
    assert_eq!(run.stdout, "");
    assert_eq!(run.code, Some(2));
}

#[test]
fn reports_both_entry_files_on_one_line() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    fs::write(repo.join("AGENTS.md"), "x".repeat(10_957)).unwrap();
    fs::write(repo.join("CLAUDE.md"), "@AGENTS.md\n").unwrap();
    assert_ok(
        &check(&sandbox, &repo),
        "ok: AGENTS.md 2,740 tokens, CLAUDE.md 3 tokens (limit 4,000, estimated)",
    );
}

#[test]
fn a_file_exactly_at_the_limit_passes() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    fs::write(repo.join("AGENTS.md"), "x".repeat(16_000)).unwrap();
    assert_ok(
        &check(&sandbox, &repo),
        "ok: AGENTS.md 4,000 tokens (limit 4,000, estimated)",
    );
}

#[test]
fn a_file_just_over_the_limit_fails() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    fs::write(repo.join("AGENTS.md"), "x".repeat(16_001)).unwrap();
    fs::write(repo.join("CLAUDE.md"), "@AGENTS.md\n").unwrap();
    let run = check(&sandbox, &repo);
    assert_problem(&run, &["AGENTS.md", "4,001 tokens", "4,000", "Shorten it"]);
    let lines: Vec<_> = run.stdout.lines().collect();
    assert_eq!(
        lines[1..],
        ["failed: 1 problem, within the limit: CLAUDE.md 3 tokens"]
    );
}

#[test]
fn every_file_over_the_limit_has_its_own_line() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    fs::write(repo.join("AGENTS.md"), "x".repeat(20_000)).unwrap();
    fs::write(repo.join("CLAUDE.md"), "x".repeat(24_000)).unwrap();
    let run = check(&sandbox, &repo);
    assert_eq!(run.code, Some(1));
    let lines: Vec<_> = run.stdout.lines().collect();
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(lines[0].starts_with("error: AGENTS.md is 5,000 tokens"));
    assert!(lines[1].starts_with("error: CLAUDE.md is 6,000 tokens"));
    assert_eq!(lines[2], "failed: 2 problems");
}

/// E-001.
#[test]
fn line_endings_and_a_byte_order_mark_do_not_change_the_estimate() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let text = "line\n".repeat(3_200);
    fs::write(repo.join("AGENTS.md"), &text).unwrap();
    let windows = format!("\u{feff}{}", text.replace('\n', "\r\n"));
    fs::write(repo.join("CLAUDE.md"), windows).unwrap();
    assert_ok(
        &check(&sandbox, &repo),
        "ok: AGENTS.md 4,000 tokens, CLAUDE.md 4,000 tokens (limit 4,000, estimated)",
    );
}

/// E-002.
#[test]
fn a_binary_entry_file_is_still_estimated() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    fs::write(repo.join("AGENTS.md"), b"\x00\xff\xfe\x00".repeat(2)).unwrap();
    assert_ok(
        &check(&sandbox, &repo),
        "ok: AGENTS.md 2 tokens (limit 4,000, estimated)",
    );
}

/// E-010.
#[test]
fn a_subfolder_gives_the_same_result() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let subfolder = repo.join("src/deep");
    fs::create_dir_all(&subfolder).unwrap();
    fs::write(repo.join("AGENTS.md"), "top").unwrap();
    // Nested entry files are not checked yet.
    fs::write(subfolder.join("AGENTS.md"), "x".repeat(20_000)).unwrap();
    assert_ok(
        &check(&sandbox, &subfolder),
        "ok: AGENTS.md 1 token (limit 4,000, estimated)",
    );
}

/// E-011.
#[test]
fn outside_a_repository_is_an_error() {
    let sandbox = Sandbox::new();
    let folder = sandbox.path("plain");
    fs::create_dir(&folder).unwrap();
    assert_failure(
        &check(&sandbox, &folder),
        &["not in a Git repository", "git init"],
    );
}

/// E-011.
#[test]
fn a_missing_git_is_an_error() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let empty = sandbox.path("empty");
    fs::create_dir(&empty).unwrap();
    let run = run(sandbox.loadline(&repo, &["check"]).env("PATH", empty));
    assert_failure(&run, &["could not find Git", "Install it"]);
}

/// E-012. The other tests use repositories with no commits.
#[test]
fn a_repository_with_commits_is_checked_as_it_is_on_disk() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    fs::write(repo.join("AGENTS.md"), "x".repeat(20_000)).unwrap();
    sandbox.commit(&repo);
    fs::write(repo.join("AGENTS.md"), "short").unwrap();
    assert_ok(
        &check(&sandbox, &repo),
        "ok: AGENTS.md 2 tokens (limit 4,000, estimated)",
    );
}

/// E-013.
#[test]
fn a_repository_without_a_working_tree_is_an_error() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    sandbox.git(&repo, &["init", "--quiet", "--bare", "../bare.git"]);
    for folder in [sandbox.path("bare.git"), repo.join(".git")] {
        assert_failure(
            &check(&sandbox, &folder),
            &["bare repository", "git worktree add"],
        );
    }
}

/// E-014.
#[test]
fn a_linked_worktree_is_checked_instead_of_the_main_one() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    fs::write(repo.join("AGENTS.md"), "text").unwrap();
    sandbox.commit(&repo);
    let add = ["worktree", "add", "--quiet", "--detach", "../linked"];
    sandbox.git(&repo, &add);
    fs::write(repo.join("AGENTS.md"), "x".repeat(20_000)).unwrap();
    assert_ok(
        &check(&sandbox, &sandbox.path("linked")),
        "ok: AGENTS.md 1 token (limit 4,000, estimated)",
    );
}

/// E-014.
#[test]
fn a_submodule_is_checked_separately_from_its_parent() {
    let sandbox = Sandbox::new();
    let library = sandbox.repo("library");
    fs::write(library.join("AGENTS.md"), "x".repeat(400)).unwrap();
    sandbox.commit(&library);
    let parent = sandbox.repo("parent");
    fs::write(parent.join("CLAUDE.md"), "text").unwrap();
    // By default, Git does not clone submodules from a local path.
    let allow = ["-c", "protocol.file.allow=always"];
    let add = ["submodule", "--quiet", "add", "../library", "module"];
    sandbox.git(&parent, &[&allow[..], &add[..]].concat());
    assert_ok(
        &check(&sandbox, &parent.join("module")),
        "ok: AGENTS.md 100 tokens (limit 4,000, estimated)",
    );
    assert_ok(
        &check(&sandbox, &parent),
        "ok: CLAUDE.md 1 token (limit 4,000, estimated)",
    );
}

/// E-017.
#[test]
fn no_entry_files_is_fine() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let nothing = "ok: nothing to check, because there is no AGENTS.md or CLAUDE.md \
                   at the top of this repository";
    assert_ok(&check(&sandbox, &repo), nothing);
    // A folder with the same name is not an entry file.
    fs::create_dir(repo.join("AGENTS.md")).unwrap();
    assert_ok(&check(&sandbox, &repo), nothing);
}

#[test]
fn an_empty_entry_file_has_no_tokens() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    fs::write(repo.join("AGENTS.md"), "").unwrap();
    assert_ok(
        &check(&sandbox, &repo),
        "ok: AGENTS.md 0 tokens (limit 4,000, estimated)",
    );
}

#[test]
fn a_repository_path_may_have_spaces_and_non_english_characters() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("dépôt 日本 ship");
    fs::write(repo.join("AGENTS.md"), "text").unwrap();
    assert_ok(
        &check(&sandbox, &repo),
        "ok: AGENTS.md 1 token (limit 4,000, estimated)",
    );
}

// Other platforms do not allow folder names that are not valid Unicode.
#[cfg(target_os = "linux")]
#[test]
fn a_repository_path_may_be_any_bytes() {
    use std::os::unix::ffi::OsStrExt;

    let sandbox = Sandbox::new();
    let repo = sandbox.repo(std::ffi::OsStr::from_bytes(b"caf\xe9\nname\n"));
    fs::write(repo.join("AGENTS.md"), "text").unwrap();
    assert_ok(
        &check(&sandbox, &repo),
        "ok: AGENTS.md 1 token (limit 4,000, estimated)",
    );
}

/// Git runs hooks with GIT_DIR set, which would otherwise make Git treat the
/// current folder as the top of the repository.
#[test]
fn git_dir_from_a_hook_does_not_change_the_result() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    fs::write(repo.join("AGENTS.md"), "text").unwrap();
    fs::create_dir(repo.join("src")).unwrap();
    for (folder, git_dir) in [
        (repo.clone(), ".git".into()),
        (repo.join("src"), repo.join(".git")),
    ] {
        let run = run(sandbox
            .loadline(&folder, &["check"])
            .env("GIT_DIR", git_dir));
        assert_ok(&run, "ok: AGENTS.md 1 token (limit 4,000, estimated)");
    }
}

#[test]
fn an_explicit_working_tree_is_respected() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let tree = sandbox.path("tree");
    fs::create_dir(&tree).unwrap();
    fs::write(tree.join("AGENTS.md"), "text").unwrap();
    let run = run(sandbox
        .loadline(&tree, &["check"])
        .env("GIT_DIR", repo.join(".git"))
        .env("GIT_WORK_TREE", &tree));
    assert_ok(&run, "ok: AGENTS.md 1 token (limit 4,000, estimated)");
}

/// E-006. Git strips some control characters from its messages, but not the
/// ones that change the direction of text.
#[test]
fn messages_from_git_are_kept_but_made_safe_to_print() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("safe\u{202e}evil");
    let run = run(sandbox
        .loadline(&repo, &["check"])
        // Git's own way to test this without changing the owner of a file.
        .env("GIT_TEST_ASSUME_DIFFERENT_OWNER", "1"));
    assert_failure(
        &run,
        &["dubious ownership", "safe.directory", r"safe\u{202e}evil"],
    );
    let unsafe_character = |c: char| c != '\n' && (c.is_control() || c == '\u{202e}');
    assert!(!run.stderr.contains(unsafe_character), "{run:?}");
}

/// Git's words matter here, because the folder looks like a repository. They
/// differ between versions of Git, so only the start of its message is expected.
#[test]
fn a_damaged_repository_is_not_reported_as_no_repository() {
    let sandbox = Sandbox::new();
    let folder = sandbox.path("damaged");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join(".git"), "gitdir: gone\x1b[31m\n").unwrap();
    let run = check(&sandbox, &folder);
    assert_failure(&run, &["Git could not open", "fatal:"]);
    assert!(!run.stderr.contains("not in a Git repository"), "{run:?}");
    assert!(!run.stderr.contains('\x1b'), "{run:?}");
}

/// Loadline recognises Git's messages by their English text.
///
/// Unix only, because the fake Git is a shell script, and Windows would only
/// run a `git.exe`.
#[cfg(unix)]
#[test]
fn git_runs_in_english_whatever_the_locale() {
    let sandbox = Sandbox::new();
    let bin = sandbox.path("bin");
    fs::create_dir(&bin).unwrap();
    // Another process writes the script. If this one did, a process started by
    // another test at that moment could inherit the file while it is open for
    // writing, and running the script would fail with "text file busy".
    let write = r#"printf '%s\n' '#!/bin/sh' 'echo "fatal: LC_ALL is <$LC_ALL>" >&2' 'exit 128' >git
        chmod +x git"#;
    let status = std::process::Command::new("sh")
        .args(["-e", "-c", write])
        .current_dir(&bin)
        .status()
        .unwrap();
    assert!(status.success());
    let run = run(sandbox
        .loadline(&bin, &["check"])
        .env("PATH", &bin)
        .env("LANG", "fr_FR.UTF-8")
        .env("LC_ALL", "fr_FR.UTF-8"));
    assert_failure(&run, &["fatal: LC_ALL is <C>"]);
}

#[test]
fn a_closed_pipe_is_not_an_error() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let run = run(sandbox.loadline(&repo, &["check"]).stdout(writer));
    assert_eq!(run.stderr, "");
    assert_eq!(run.code, Some(0));
}

/// Creating symlinks on Windows needs a privilege that a user may not have.
#[cfg(unix)]
mod symlinks {
    use super::*;
    use std::os::unix::fs::symlink;

    /// E-005.
    #[test]
    fn a_link_to_the_other_entry_file_is_read() {
        for (file, link) in [("AGENTS.md", "CLAUDE.md"), ("CLAUDE.md", "AGENTS.md")] {
            let sandbox = Sandbox::new();
            let repo = sandbox.repo("repo");
            fs::write(repo.join(file), "x".repeat(400)).unwrap();
            symlink(file, repo.join(link)).unwrap();
            assert_ok(
                &check(&sandbox, &repo),
                "ok: AGENTS.md 100 tokens, CLAUDE.md 100 tokens (limit 4,000, estimated)",
            );
        }
    }

    #[test]
    fn a_link_to_another_file_in_the_repository_is_read() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        fs::create_dir(repo.join("docs")).unwrap();
        fs::write(repo.join("docs/agents.md"), "x".repeat(400)).unwrap();
        symlink("docs/agents.md", repo.join("AGENTS.md")).unwrap();
        symlink(repo.join("docs/agents.md"), repo.join("CLAUDE.md")).unwrap();
        assert_ok(
            &check(&sandbox, &repo),
            "ok: AGENTS.md 100 tokens, CLAUDE.md 100 tokens (limit 4,000, estimated)",
        );
    }

    /// E-004.
    #[test]
    fn a_link_out_of_the_repository_is_not_followed() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        // The shared prefix must not make this look like part of the repository.
        let outside = sandbox.path("repo-outside");
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("AGENTS.md"), "text").unwrap();
        symlink("../repo-outside/AGENTS.md", repo.join("AGENTS.md")).unwrap();
        // The link itself points inside, but goes through a folder that does not.
        symlink(&outside, repo.join("docs")).unwrap();
        symlink("docs/AGENTS.md", repo.join("CLAUDE.md")).unwrap();
        let run = check(&sandbox, &repo);
        assert_problem(&run, &["AGENTS.md", "leads out of the repository"]);
        let second = run.stdout.lines().nth(1).unwrap();
        assert!(second.starts_with("error: CLAUDE.md"), "{second:?}");
        assert!(second.contains("leads out of the repository"));
        assert!(run.stdout.ends_with("failed: 2 problems\n"));
    }

    /// E-004.
    #[test]
    fn a_broken_link_is_not_a_missing_file() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        symlink("gone.md", repo.join("AGENTS.md")).unwrap();
        let run = check(&sandbox, &repo);
        assert_problem(&run, &["AGENTS.md", "does not exist"]);
    }

    #[test]
    fn a_file_that_cannot_be_read_is_a_problem() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        // Permissions would not stop the tests from reading it if run as root.
        symlink("AGENTS.md", repo.join("AGENTS.md")).unwrap();
        fs::write(repo.join("CLAUDE.md"), "text").unwrap();
        let run = check(&sandbox, &repo);
        assert_problem(&run, &["AGENTS.md", "cannot be measured"]);
        assert!(run.stdout.contains("CLAUDE.md 1 token"), "{run:?}");
    }

    /// Opening a named pipe would wait forever. A socket stands in for one,
    /// because the standard library can create it.
    #[test]
    fn something_other_than_a_file_is_a_problem() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        let _socket = std::os::unix::net::UnixListener::bind(repo.join("AGENTS.md")).unwrap();
        let run = check(&sandbox, &repo);
        assert_problem(&run, &["AGENTS.md", "not a regular file"]);
    }
}
