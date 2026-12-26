//! `loadline check` in temporary repositories.

mod common;

use std::fs;
use std::path::Path;

use common::{Run, Sandbox, assert_failure, assert_ok, assert_problem, check, run, write};

const NOTHING: &str = "ok: nothing to check, because this repository has no AGENTS.md, \
                       CLAUDE.md, GEMINI.md or .github/copilot-instructions.md \
                       (files that Git ignores are not checked)";

#[test]
fn reports_both_entry_files_on_one_line() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    fs::write(repo.join("AGENTS.md"), "x".repeat(10_957)).unwrap();
    fs::write(repo.join("CLAUDE.md"), "@AGENTS.md\n").unwrap();
    assert_ok(
        &check(&sandbox, &repo),
        "ok: CLAUDE.md 2,743 tokens with 1 import, AGENTS.md 2,740 tokens \
         (limit 4,000, estimated)",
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
    fs::write(repo.join("CLAUDE.md"), "Be brief.\n").unwrap();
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
    fs::write(subfolder.join("AGENTS.md"), "x".repeat(400)).unwrap();
    for folder in [&repo, &repo.join("src"), &subfolder] {
        assert_ok(
            &check(&sandbox, folder),
            "ok: src/deep/AGENTS.md 100 tokens, AGENTS.md 1 token (limit 4,000, estimated)",
        );
    }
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
    assert_ok(&check(&sandbox, &repo), NOTHING);
    // A folder with the same name is not an entry file.
    fs::create_dir(repo.join("AGENTS.md")).unwrap();
    assert_ok(&check(&sandbox, &repo), NOTHING);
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
fn every_kind_of_entry_file_is_found() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    for path in [
        "GEMINI.md",
        "app/CLAUDE.md",
        "app/.hidden/AGENTS.md",
        "app/deep/er/GEMINI.md",
        ".github/copilot-instructions.md",
    ] {
        write(&repo, path, "x".repeat(20_000));
    }
    let run = check(&sandbox, &repo);
    assert_eq!(run.code, Some(1));
    let named: Vec<_> = run
        .stdout
        .lines()
        .map(|line| line.split(" is ").next().unwrap())
        .collect();
    assert_eq!(
        named,
        [
            "error: .github/copilot-instructions.md",
            "error: GEMINI.md",
            "error: app/.hidden/AGENTS.md",
            "error: app/CLAUDE.md",
            "error: app/deep/er/GEMINI.md",
            "failed: 5 problems",
        ]
    );
}

#[test]
fn similar_names_are_not_entry_files() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    for path in [
        "agents.md",
        "docs/Claude.md",
        "MY-AGENTS.md",
        "AGENTS.md.bak",
        "AGENTS.markdown",
        "copilot-instructions.md",
        "docs/.github/copilot-instructions.md",
        "CLAUDE.md/notes.txt",
    ] {
        write(&repo, path, "x".repeat(20_000));
    }
    assert_ok(&check(&sandbox, &repo), NOTHING);
}

#[test]
fn only_the_three_largest_files_are_named() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "AGENTS.md", "x".repeat(4));
    write(&repo, "b/AGENTS.md", "x".repeat(400));
    write(&repo, "c/AGENTS.md", "x".repeat(8_000));
    assert_ok(
        &check(&sandbox, &repo),
        "ok: c/AGENTS.md 2,000 tokens, b/AGENTS.md 100 tokens, AGENTS.md 1 token \
         (limit 4,000, estimated)",
    );
    // Files of the same size are in order of their paths.
    write(&repo, "a/AGENTS.md", "x".repeat(400));
    write(&repo, "d/AGENTS.md", "x".repeat(400));
    let named = "c/AGENTS.md 2,000 tokens, a/AGENTS.md 100 tokens, b/AGENTS.md 100 tokens \
                 and 2 more";
    assert_ok(
        &check(&sandbox, &repo),
        &format!("ok: {named} (limit 4,000, estimated)"),
    );
    write(&repo, "e/AGENTS.md", "x".repeat(20_000));
    let run = check(&sandbox, &repo);
    assert_problem(&run, &["e/AGENTS.md is 5,000 tokens"]);
    let last = run.stdout.lines().last().unwrap();
    assert_eq!(
        last,
        format!("failed: 1 problem, within the limit: {named}")
    );
}

/// E-007.
#[test]
fn file_names_may_have_spaces_quotes_and_non_english_characters() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "it's 日本/Zoë/AGENTS.md", "tracked");
    sandbox.commit(&repo);
    write(&repo, "a  b/été/AGENTS.md", "x");
    assert_ok(
        &check(&sandbox, &repo),
        "ok: it's 日本/Zoë/AGENTS.md 2 tokens, a  b/été/AGENTS.md 1 token \
         (limit 4,000, estimated)",
    );
}

/// E-006 and E-007. Windows does not allow these names.
#[cfg(unix)]
#[test]
fn file_names_cannot_break_the_report() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "a\nb\"c\\\x1b[31m\t/AGENTS.md", "tracked");
    sandbox.commit(&repo);
    write(&repo, "*:(top)\u{202e}/AGENTS.md", "x");
    assert_ok(
        &check(&sandbox, &repo),
        "ok: a\\nb\"c\\\\u{1b}[31m\\t/AGENTS.md 2 tokens, \
         *:(top)\\u{202e}/AGENTS.md 1 token (limit 4,000, estimated)",
    );
}

/// E-007. Other platforms do not allow names that are not valid Unicode.
#[cfg(target_os = "linux")]
#[test]
fn file_names_may_be_any_bytes() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, OsStr::from_bytes(b"caf\xe9/AGENTS.md"), "tracked");
    sandbox.commit(&repo);
    write(&repo, OsStr::from_bytes(b"\xff/AGENTS.md"), "x");
    assert_ok(
        &check(&sandbox, &repo),
        "ok: caf\u{fffd}/AGENTS.md 2 tokens, \u{fffd}/AGENTS.md 1 token (limit 4,000, estimated)",
    );
}

/// E-014.
#[test]
fn a_shallow_clone_is_checked() {
    let sandbox = Sandbox::new();
    let origin = sandbox.repo("origin");
    write(&origin, "docs/AGENTS.md", "text");
    sandbox.commit(&origin);
    write(&origin, "docs/AGENTS.md", "longer text");
    sandbox.commit(&origin);
    // Git ignores the depth of a local clone unless told not to.
    let clone = ["clone", "--quiet", "--no-local", "--depth=1", "../origin"];
    sandbox.git(&origin, &[&clone[..], &["../clone"]].concat());
    let shallow = sandbox.path("clone");
    let commits = sandbox.git(&shallow, &["rev-list", "--count", "HEAD"]);
    assert_eq!(commits, "1");
    assert_ok(
        &check(&sandbox, &shallow),
        "ok: docs/AGENTS.md 3 tokens (limit 4,000, estimated)",
    );
}

/// E-014. Git treats a nested repository as a separate one, even if it is not
/// a submodule.
#[test]
fn an_untracked_nested_repository_is_left_out() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "AGENTS.md", "text");
    let empty = sandbox.repo("repo/empty");
    write(&empty, "AGENTS.md", "x".repeat(20_000));
    let nested = sandbox.repo("repo/nested");
    write(&nested, "docs/AGENTS.md", "x".repeat(20_000));
    sandbox.commit(&nested);
    assert_ok(
        &check(&sandbox, &repo),
        "ok: AGENTS.md 1 token (limit 4,000, estimated)",
    );
}

/// E-015.
#[test]
fn a_tracked_file_that_was_deleted_is_ignored() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "AGENTS.md", "text");
    write(&repo, "gone/AGENTS.md", "text");
    write(&repo, "CLAUDE.md", "text");
    write(&repo, "GEMINI.md", "text");
    sandbox.commit(&repo);
    fs::remove_dir_all(repo.join("gone")).unwrap();
    fs::remove_file(repo.join("CLAUDE.md")).unwrap();
    // A folder has taken the place of this one.
    fs::remove_file(repo.join("GEMINI.md")).unwrap();
    write(&repo, "GEMINI.md/notes.txt", "text");
    assert_ok(
        &check(&sandbox, &repo),
        "ok: AGENTS.md 1 token (limit 4,000, estimated)",
    );
}

/// E-016.
#[test]
fn only_untracked_files_can_be_ignored() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "build/AGENTS.md", "tracked");
    sandbox.commit(&repo);
    write(&repo, ".gitignore", "build/\nCLAUDE.md\n");
    write(&repo, "build/CLAUDE.md", "x".repeat(20_000));
    write(&repo, "CLAUDE.md", "x".repeat(20_000));
    write(&repo, "src/AGENTS.md", "x");
    // The top is also found from inside an ignored folder.
    for folder in [&repo, &repo.join("build")] {
        assert_ok(
            &check(&sandbox, folder),
            "ok: build/AGENTS.md 2 tokens, src/AGENTS.md 1 token (limit 4,000, estimated)",
        );
    }
}

/// The index holds three versions of the file, but there is one on disk.
#[test]
fn a_file_with_a_merge_conflict_is_listed_once() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "AGENTS.md", "base\n");
    sandbox.commit(&repo);
    sandbox.git(&repo, &["checkout", "--quiet", "-b", "ours"]);
    write(&repo, "AGENTS.md", "ours\n");
    sandbox.commit(&repo);
    sandbox.git(&repo, &["checkout", "--quiet", "-b", "theirs", "HEAD~1"]);
    write(&repo, "AGENTS.md", "theirs\n");
    sandbox.commit(&repo);
    let merge = sandbox
        .command("git", &repo)
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
        .args(["merge", "--quiet", "ours"])
        .output()
        .unwrap();
    assert!(!merge.status.success(), "{merge:?}");
    let stages = sandbox.git(&repo, &["ls-files", "--stage"]);
    assert_eq!(stages.lines().count(), 3);

    let run = check(&sandbox, &repo);
    let lines: Vec<_> = run.stdout.lines().collect();
    let [error, last] = lines[..] else {
        panic!("{run:?}");
    };
    assert!(error.starts_with("error: AGENTS.md:1: "), "{run:?}");
    assert_eq!(last.matches("AGENTS.md").count(), 1, "{run:?}");
    assert_eq!(run.code, Some(1));
}

/// E-018. Both settings are shell commands, which Git runs even on Windows,
/// where it brings its own shell.
mod programs_named_in_the_config {
    use super::*;

    #[test]
    fn a_file_system_monitor_is_not_run() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, "AGENTS.md", "text");
        sandbox.commit(&repo);
        // Git adds arguments, which the last character turns into a comment.
        let monitor = "touch ../ran #";
        sandbox.git(&repo, &["config", "core.fsmonitor", monitor]);
        let ran = sandbox.path("ran");

        // Without this, the test would pass if Git had never used the setting.
        sandbox.git(&repo, &["status"]);
        assert!(ran.exists());
        fs::remove_file(&ran).unwrap();

        assert_ok(
            &check(&sandbox, &repo),
            "ok: AGENTS.md 1 token (limit 4,000, estimated)",
        );
        assert!(!ran.exists());
    }

    /// A partial clone that lacks docs/.gitignore, which Git needs to list
    /// untracked files. Git fetches it, with programs that the config can choose.
    fn clone_with_a_missing_object(sandbox: &Sandbox) -> std::path::PathBuf {
        let origin = sandbox.repo("origin");
        write(&origin, "docs/.gitignore", "*.tmp\n");
        write(&origin, "README.md", "text");
        sandbox.commit(&origin);
        sandbox.git(&origin, &["config", "uploadpack.allowFilter", "true"]);
        let clone = ["clone", "--quiet", "--no-local", "--no-checkout"];
        let from = ["--filter=blob:none", "../origin", "../partial"];
        sandbox.git(&origin, &[&clone[..], &from[..]].concat());
        let repo = sandbox.path("partial");
        sandbox.git(
            &repo,
            &["sparse-checkout", "set", "--no-cone", "/README.md"],
        );
        sandbox.git(&repo, &["checkout", "--quiet"]);
        write(&repo, "docs/AGENTS.md", "text");
        repo
    }

    /// Runs plain Git in a way that needs the missing object. It may fail.
    fn list_untracked(sandbox: &Sandbox, repo: &Path) {
        let mut others = sandbox.command("git", repo);
        others.args(["ls-files", "--others", "--exclude-standard"]);
        others.output().unwrap();
    }

    /// Without the object, some versions of Git stop with an error. Others, such
    /// as 2.55, go on as if there were no .gitignore.
    #[track_caller]
    fn assert_refused_or_ok(run: &Run) {
        if run.code == Some(2) {
            assert_failure(run, &["Git could not open", "fatal:"]);
        } else {
            assert_ok(run, "ok: docs/AGENTS.md 1 token (limit 4,000, estimated)");
        }
    }

    #[test]
    fn missing_objects_are_not_fetched() {
        let sandbox = Sandbox::new();
        let repo = clone_with_a_missing_object(&sandbox);
        let fetch = "touch ../ran; false";
        sandbox.git(&repo, &["config", "remote.origin.uploadpack", fetch]);
        let ran = sandbox.path("ran");

        list_untracked(&sandbox, &repo);
        assert!(ran.exists());
        fs::remove_file(&ran).unwrap();

        let run = check(&sandbox, &repo);
        assert!(!ran.exists(), "{run:?}");
        assert_refused_or_ok(&run);
    }

    /// The missing object is not needed to say which files Git ignores.
    #[test]
    fn nothing_is_fetched_to_look_for_ignored_files() {
        let sandbox = Sandbox::new();
        let repo = clone_with_a_missing_object(&sandbox);
        write(&repo, ".gitignore", "*.local.md\n");
        // With this on disk, Git can list the files without the object.
        write(&repo, "docs/.gitignore", "");
        write(&repo, "docs/AGENTS.md", "@a.local.md @other/b.local.md");
        let fetch = "touch ../ran; false";
        sandbox.git(&repo, &["config", "remote.origin.uploadpack", fetch]);
        sandbox.git(&repo, &["config", "core.fsmonitor", "touch ../ran #"]);
        let run = check(&sandbox, &repo);
        assert_eq!(
            run.stdout.matches("and Git ignores it").count(),
            2,
            "{run:?}"
        );
        assert!(!sandbox.path("ran").exists(), "{run:?}");
    }

    /// Git 2.44.0, among others, ignores GIT_NO_LAZY_FETCH. A script stands in
    /// for such a version by hiding the variable from the installed Git.
    ///
    /// Unix only, because Windows would only run a `git.exe`.
    #[cfg(unix)]
    #[test]
    fn a_git_that_always_fetches_runs_nothing() {
        let upload_pack = [("remote.origin.uploadpack", "touch ../ran; false")];
        let alias = [
            ("remote.origin.vcs", "none"),
            ("alias.remote-none", "!touch ../ran"),
        ];
        // Unpacking a bundle creates references, which runs the hook below.
        let bundle = [("fetch.bundleURI", "../bundle")];
        for settings in [&upload_pack[..], &alias, &bundle] {
            // Each needs its own clone, because a fetch may bring the object.
            let prepare = || {
                let sandbox = Sandbox::new();
                let repo = clone_with_a_missing_object(&sandbox);
                let all = ["bundle", "create", "--quiet", "../bundle", "--all"];
                sandbox.git(&sandbox.path("origin"), &all);
                let hook = repo.join(".git/hooks/reference-transaction");
                write_script(&hook, "#!/bin/sh\ntouch ../ran\n");
                for (name, value) in settings {
                    sandbox.git(&repo, &["config", name, value]);
                }
                assert!(!sandbox.path("ran").exists());
                (sandbox, repo)
            };

            let (sandbox, repo) = prepare();
            list_untracked(&sandbox, &repo);
            // Versions of Git before 2.40 do not know the bundle setting, so
            // that case can only fail on later ones.
            assert!(sandbox.path("ran").exists() || settings == bundle);

            let (sandbox, repo) = prepare();
            let path = path_with_a_git_that_always_fetches(&sandbox);
            let run = run(sandbox.loadline(&repo, &["check"]).env("PATH", path));
            assert!(!sandbox.path("ran").exists(), "{settings:?}: {run:?}");
            // Git writes these for a bundle, even if no hook may run.
            let bundles = sandbox.git(&repo, &["for-each-ref", "refs/bundles"]);
            assert_eq!(bundles, "", "{settings:?}: {run:?}");
            assert_refused_or_ok(&run);
        }
    }

    #[cfg(unix)]
    fn path_with_a_git_that_always_fetches(sandbox: &Sandbox) -> std::ffi::OsString {
        let path = std::env::var_os("PATH").unwrap();
        let git = std::env::split_paths(&path)
            .map(|folder| folder.join("git"))
            .find(|git| git.is_file())
            .unwrap();
        let bin = sandbox.path("bin");
        fs::create_dir(&bin).unwrap();
        let script = format!(
            "#!/bin/sh\nunset GIT_NO_LAZY_FETCH\nexec '{}' \"$@\"\n",
            git.display()
        );
        write_script(&bin.join("git"), &script);
        std::env::join_paths([bin].into_iter().chain(std::env::split_paths(&path))).unwrap()
    }

    /// Another process writes the script, for the reason given in
    /// `git_runs_in_english_whatever_the_locale`.
    #[cfg(unix)]
    fn write_script(path: &Path, script: &str) {
        let write = r#"mkdir -p "${1%/*}"; printf %s "$2" >"$1"; chmod +x "$1""#;
        let status = std::process::Command::new("sh")
            .args(["-e", "-c", write, "sh"])
            .args([path.as_os_str(), script.as_ref()])
            .status()
            .unwrap();
        assert!(status.success());
    }
}

/// E-019. Git gives some hooks a temporary index, and one repository's hook
/// may run Loadline in another.
#[test]
fn the_index_of_a_hook_does_not_change_the_result() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "AGENTS.md", "text");
    sandbox.commit(&repo);
    // Known only from the index, because Git would otherwise ignore it.
    write(&repo, ".gitignore", "AGENTS.md\n");
    let run = run(sandbox
        .loadline(&repo, &["check"])
        .env("GIT_DIR", ".git")
        .env("GIT_INDEX_FILE", sandbox.path("other-index")));
    assert_ok(&run, "ok: AGENTS.md 1 token (limit 4,000, estimated)");
}

/// E-019.
#[test]
fn the_common_folder_of_another_repository_is_ignored() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "AGENTS.md", "text");
    let run = run(sandbox
        .loadline(&repo, &["check"])
        .env("GIT_DIR", ".git")
        .env("GIT_COMMON_DIR", sandbox.path("gone")));
    assert_ok(&run, "ok: AGENTS.md 1 token (limit 4,000, estimated)");
}

/// Git takes these paths from the current folder, not from the top.
#[test]
fn an_explicit_working_tree_may_be_relative() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "gone.md", "text");
    sandbox.commit(&repo);
    let tree = sandbox.path("tree");
    write(&tree, "AGENTS.md", "text");
    write(&tree, "a/b/AGENTS.md", "longer");
    let run = run(sandbox
        .loadline(&tree.join("a/b"), &["check"])
        .env("GIT_DIR", "../../../repo/.git")
        .env("GIT_WORK_TREE", "../..")
        .env("GIT_LITERAL_PATHSPECS", "1"));
    assert_ok(
        &run,
        "ok: a/b/AGENTS.md 2 tokens, AGENTS.md 1 token (limit 4,000, estimated)",
    );
}

#[test]
fn a_damaged_index_is_an_error() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "AGENTS.md", "text");
    write(&repo, ".git/index", "not an index");
    assert_failure(&check(&sandbox, &repo), &["Git could not", "fatal:"]);
}

/// E-008. Git checks symlinks out as text files where it cannot create them.
/// It can be told to do that on every platform.
mod links_checked_out_as_files {
    use super::*;

    /// A repository with these links from a path to a target, checked out by Git.
    fn repo_with_links(sandbox: &Sandbox, links: &[(&str, &str)]) -> std::path::PathBuf {
        let repo = sandbox.repo("repo");
        sandbox.git(&repo, &["config", "core.symlinks", "false"]);
        write(&repo, "AGENTS.md", "x".repeat(400));
        for (path, target) in links {
            write(&repo, "target", target);
            let object = sandbox.git(&repo, &["hash-object", "-w", "target"]);
            let entry = format!("120000,{object},{path}");
            sandbox.git(&repo, &["update-index", "--add", "--cacheinfo", &entry]);
        }
        fs::remove_file(repo.join("target")).unwrap();
        sandbox.git(&repo, &["checkout-index", "--all"]);
        for (path, target) in links {
            assert_eq!(fs::read_to_string(repo.join(path)).unwrap(), *target);
        }
        repo
    }

    #[test]
    fn the_target_is_measured() {
        let sandbox = Sandbox::new();
        let links = [
            ("CLAUDE.md", "AGENTS.md"),
            ("docs/deep/CLAUDE.md", "../../AGENTS.md"),
            // A link to another link.
            ("docs/GEMINI.md", "deep/CLAUDE.md"),
        ];
        let repo = repo_with_links(&sandbox, &links);
        for folder in [&repo, &repo.join("docs")] {
            assert_ok(
                &check(&sandbox, folder),
                "ok: AGENTS.md 100 tokens, CLAUDE.md 100 tokens, docs/GEMINI.md 100 tokens \
                 and 1 more (limit 4,000, estimated)",
            );
        }
        write(&repo, "AGENTS.md", "x".repeat(20_000));
        let run = check(&sandbox, &repo);
        assert_eq!(run.stdout.matches(" is 5,000 tokens").count(), 1, "{run:?}");
        let others = "CLAUDE.md, docs/GEMINI.md and docs/deep/CLAUDE.md load it too.";
        assert_problem(&run, &["AGENTS.md is 5,000 tokens", others]);
    }

    /// This entry file is read without looking for imports.
    #[test]
    fn copilot_instructions_may_be_a_link() {
        let sandbox = Sandbox::new();
        let links = [(".github/copilot-instructions.md", "../AGENTS.md")];
        let repo = repo_with_links(&sandbox, &links);
        assert_ok(
            &check(&sandbox, &repo),
            "ok: .github/copilot-instructions.md 100 tokens, AGENTS.md 100 tokens \
             (limit 4,000, estimated)",
        );
    }

    #[test]
    fn unsafe_and_broken_targets_are_problems() {
        for (target, reason) in [
            ("gone.md", "does not exist"),
            ("../outside.md", "leads out of the repository"),
            ("/", "leads out of the repository"),
            ("CLAUDE.md", "too many levels"),
        ] {
            let sandbox = Sandbox::new();
            let repo = repo_with_links(&sandbox, &[("CLAUDE.md", target)]);
            fs::write(sandbox.path("outside.md"), "text").unwrap();
            let run = check(&sandbox, &repo);
            assert_problem(&run, &["error: CLAUDE.md cannot be measured", reason]);
        }
    }

    /// Following a chain of any length from each of its links would be slow.
    #[test]
    fn a_chain_of_more_than_40_links_is_a_problem() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, "AGENTS.md", "x".repeat(400));
        let mut links = vec![
            ("CLAUDE.md".to_owned(), "link-1".to_owned()),
            ("GEMINI.md".to_owned(), "link-2".to_owned()),
            ("link-40".to_owned(), "AGENTS.md".to_owned()),
        ];
        links.extend((1..40).map(|link| (format!("link-{link}"), format!("link-{}", link + 1))));
        // One command for all, because starting Git is slow on Windows. Git does
        // not check that this object exists.
        let mut update = vec!["update-index".to_owned(), "--add".to_owned()];
        for (path, target) in &links {
            write(&repo, path, target);
            let entry = format!("120000,{},{path}", "1".repeat(40));
            update.extend(["--cacheinfo".to_owned(), entry]);
        }
        let update: Vec<_> = update.iter().map(String::as_str).collect();
        sandbox.git(&repo, &update);
        let run = check(&sandbox, &repo);
        assert_problem(&run, &["CLAUDE.md cannot be measured", "too many levels"]);
        let last = run.stdout.lines().last().unwrap();
        assert!(last.starts_with("failed: 1 problem,"), "{run:?}");
        assert!(last.contains("GEMINI.md 100 tokens"), "{run:?}");
    }

    /// Asking Git what a link held starts a process, which is slow.
    #[test]
    fn git_is_asked_about_a_loop_only_once_per_file() {
        let sandbox = Sandbox::new();
        let links = [
            ("CLAUDE.md", "CLAUDE.md"),
            ("docs/CLAUDE.md", "GEMINI.md"),
            ("docs/GEMINI.md", "CLAUDE.md"),
        ];
        let repo = repo_with_links(&sandbox, &links);
        let trace = sandbox.path("trace");
        let run = run(sandbox.loadline(&repo, &["check"]).env("GIT_TRACE", &trace));
        assert_eq!(run.stdout.matches("too many levels").count(), 3, "{run:?}");
        let trace = fs::read_to_string(trace).unwrap();
        assert_eq!(trace.matches("git cat-file").count(), 3, "{trace}");
    }

    /// The index has a version of the link from each side, and one that both
    /// started from. The file on disk holds only one of them.
    #[test]
    fn a_broken_link_with_a_merge_conflict_is_a_problem() {
        let sandbox = Sandbox::new();
        let repo = repo_with_links(
            &sandbox,
            &[("a", "gone-1"), ("b", "gone-2"), ("c", "gone-3")],
        );
        let mut index = String::new();
        for (stage, path) in ["a", "b", "c"].iter().enumerate() {
            let object = sandbox.git(&repo, &["rev-parse", &format!(":{path}")]);
            index += &format!("120000 {object} {}\tCLAUDE.md\n", stage + 1);
        }
        let list = sandbox.path("index");
        fs::write(&list, index).unwrap();
        let update = sandbox
            .command("git", &repo)
            .args(["update-index", "--index-info"])
            .stdin(fs::File::open(list).unwrap())
            .output()
            .unwrap();
        assert!(update.status.success(), "{update:?}");
        for target in ["gone-1", "gone-2", "gone-3"] {
            write(&repo, "CLAUDE.md", target);
            let run = check(&sandbox, &repo);
            assert_problem(&run, &["CLAUDE.md cannot be measured", "does not exist"]);
        }
    }

    /// It might be a link, so it must not pass as a very small file.
    #[test]
    fn a_broken_link_that_git_cannot_confirm_is_a_problem() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        // Git does not check that this object exists.
        let entry = format!("120000,{},CLAUDE.md", "1".repeat(40));
        sandbox.git(&repo, &["update-index", "--add", "--cacheinfo", &entry]);
        write(&repo, "CLAUDE.md", "gone.md");
        let run = check(&sandbox, &repo);
        assert_problem(&run, &["CLAUDE.md cannot be measured", "does not exist"]);
    }

    #[test]
    fn a_target_that_is_a_folder_is_ignored() {
        let sandbox = Sandbox::new();
        let repo = repo_with_links(&sandbox, &[("CLAUDE.md", "docs")]);
        write(&repo, "docs/notes.txt", "text");
        assert_ok(
            &check(&sandbox, &repo),
            "ok: AGENTS.md 100 tokens (limit 4,000, estimated)",
        );
    }

    /// The index still has a link, but agents load what is on disk.
    #[test]
    fn a_file_that_replaced_a_link_is_measured_itself() {
        let sandbox = Sandbox::new();
        let repo = repo_with_links(&sandbox, &[("CLAUDE.md", "AGENTS.md")]);
        for (contents, tokens) in [
            ("@AGENTS.md\n", "103 tokens with 1 import"),
            ("Be brief", "2 tokens"),
            ("", "0 tokens"),
            (&"Use tabs.\n".repeat(1_000), "2,500 tokens"),
        ] {
            write(&repo, "CLAUDE.md", contents);
            let run = check(&sandbox, &repo);
            assert_eq!(run.code, Some(0), "{run:?}");
            assert!(
                run.stdout.contains(&format!("CLAUDE.md {tokens}")),
                "{run:?}"
            );
        }
        write(&repo, "CLAUDE.md", "x".repeat(20_000));
        assert_problem(&check(&sandbox, &repo), &["CLAUDE.md is 5,000 tokens"]);
    }

    #[test]
    fn an_import_of_a_link_counts_the_target() {
        let sandbox = Sandbox::new();
        let links = [("docs/CLAUDE.md", "../AGENTS.md"), ("broken.md", "gone.md")];
        let repo = repo_with_links(&sandbox, &links);
        write(&repo, "AGENTS.md", format!("@b.md {}", "x".repeat(394)));
        write(&repo, "b.md", "x".repeat(40));
        write(&repo, "GEMINI.md", "@docs/CLAUDE.md @AGENTS.md @broken.md");
        let run = check(&sandbox, &repo);
        assert!(
            run.stdout.starts_with(
                "warning: GEMINI.md imports @broken.md, which is not counted: it leads to a symlink"
            ),
            "{run:?}"
        );
        assert!(
            run.stdout
                .contains("ok: GEMINI.md 120 tokens with 2 imports"),
            "{run:?}"
        );
    }

    #[test]
    fn a_target_that_was_edited_is_followed() {
        let sandbox = Sandbox::new();
        let repo = repo_with_links(&sandbox, &[("CLAUDE.md", "gone.md")]);
        write(&repo, "CLAUDE.md", "AGENTS.md");
        assert_ok(
            &check(&sandbox, &repo),
            "ok: AGENTS.md 100 tokens, CLAUDE.md 100 tokens (limit 4,000, estimated)",
        );
    }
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

    /// E-004. Git still tracks the file, so it must not vanish from the report.
    #[test]
    fn a_nested_file_reached_through_a_link_is_checked() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, "a/AGENTS.md", "text");
        write(&repo, "b/AGENTS.md", "text");
        sandbox.commit(&repo);
        fs::rename(repo.join("a"), sandbox.path("outside")).unwrap();
        symlink("../outside", repo.join("a")).unwrap();
        symlink("gone.md", repo.join("b/CLAUDE.md")).unwrap();
        sandbox.git(&repo, &["add", "b"]);
        let run = check(&sandbox, &repo);
        assert_problem(&run, &["a/AGENTS.md", "leads out of the repository"]);
        let second = run.stdout.lines().nth(1).unwrap();
        assert!(second.starts_with("error: b/CLAUDE.md"), "{second:?}");
        assert!(second.contains("does not exist"), "{second:?}");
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

    /// A folder that is a link to itself stands in for one without permission,
    /// which would not stop the tests if run as root.
    #[test]
    fn a_tracked_file_that_cannot_be_examined_is_a_problem() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, "docs/AGENTS.md", "text");
        sandbox.commit(&repo);
        fs::remove_dir_all(repo.join("docs")).unwrap();
        symlink("docs", repo.join("docs")).unwrap();
        let run = check(&sandbox, &repo);
        assert_problem(&run, &["docs/AGENTS.md cannot be measured"]);
    }

    /// Opening a named pipe would wait forever. A socket stands in for one,
    /// because the standard library can create it.
    #[test]
    fn something_other_than_a_file_is_a_problem() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        // Git lists something that is not a file only where it tracks one.
        fs::write(repo.join("AGENTS.md"), "text").unwrap();
        sandbox.commit(&repo);
        fs::remove_file(repo.join("AGENTS.md")).unwrap();
        let _socket = std::os::unix::net::UnixListener::bind(repo.join("AGENTS.md")).unwrap();
        let run = check(&sandbox, &repo);
        assert_problem(&run, &["AGENTS.md", "not a regular file"]);
    }
}

/// Files that an entry file imports with `@path` count towards its size.
mod imports {
    use super::*;

    /// Asserts that the check passed with these findings, and then this line.
    #[track_caller]
    fn assert_findings(run: &Run, findings: &[&str], line: &str) {
        let expected = [findings, &[line]].concat();
        assert_eq!(run.stdout.lines().collect::<Vec<_>>(), expected);
        assert_eq!(run.stderr, "");
        assert_eq!(run.code, Some(0));
    }

    #[test]
    fn a_file_that_only_imports_another_has_the_size_of_both() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, "AGENTS.md", "x".repeat(16_000));
        write(&repo, "CLAUDE.md", "@AGENTS.md\n");
        let run = check(&sandbox, &repo);
        assert_problem(
            &run,
            &[
                "CLAUDE.md is 4,003 tokens with 1 import, over the limit of 4,000",
                "It loads AGENTS.md 4,000 tokens, CLAUDE.md 3 tokens. Shorten them",
            ],
        );
        let last = run.stdout.lines().last().unwrap();
        assert_eq!(
            last,
            "failed: 1 problem, within the limit: AGENTS.md 4,000 tokens"
        );
    }

    #[test]
    fn only_the_largest_contributors_are_named() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, "CLAUDE.md", "@a.md @b.md @c.md @d.md");
        for (path, size) in [("a.md", 4), ("b.md", 8_000), ("c.md", 40), ("d.md", 12_000)] {
            write(&repo, path, "x".repeat(size));
        }
        assert_problem(
            &check(&sandbox, &repo),
            &[
                "CLAUDE.md is 5,017 tokens with 4 imports",
                "It loads d.md 3,000 tokens, b.md 2,000 tokens, c.md 10 tokens and 2 more.",
            ],
        );
    }

    /// E-020.
    #[test]
    fn a_loop_ends_and_counts_each_file_once() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, "AGENTS.md", "@CLAUDE.md @AGENTS.md xx");
        write(&repo, "CLAUDE.md", "@docs/a.md");
        write(&repo, "docs/a.md", "@../AGENTS.md @a.md");
        assert_ok(
            &check(&sandbox, &repo),
            "ok: AGENTS.md 14 tokens with 2 imports, CLAUDE.md 14 tokens with 2 imports \
             (limit 4,000, estimated)",
        );
    }

    /// The folder before a `..` need not exist, as for agents.
    #[test]
    fn a_file_imported_by_several_spellings_counts_once() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, "docs/a.md", "x".repeat(400));
        let imports = "@docs/a.md @./docs/a.md @docs/../docs//a.md @gone/../docs/a.md, \
                       @docs/a.md#part @../repo/docs/a.md";
        write(&repo, "AGENTS.md", imports);
        // With an absolute path, which is different for every test run.
        let absolute = repo.join("docs/a.md").display().to_string();
        let absolute = format!(
            "@docs/a.md\n@{}\n",
            absolute.replace('\\', "/").replace(' ', "\\ ")
        );
        write(
            &repo,
            "sub/CLAUDE.md",
            absolute.replace("@docs", "@../docs"),
        );
        let run = check(&sandbox, &repo);
        assert_eq!(
            run.stdout.matches("tokens with 1 import").count(),
            2,
            "{run:?}"
        );
        assert!(!run.stdout.contains("note:"), "{run:?}");
        assert!(run.stdout.contains("AGENTS.md 125 tokens"), "{run:?}");
    }

    /// E-021.
    #[test]
    fn four_imports_in_a_row_are_followed_and_a_fifth_is_not() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, "CLAUDE.md", "@docs/1.md");
        write(&repo, "docs/1.md", "@2.md");
        write(&repo, "docs/2.md", "@3.md");
        write(&repo, "docs/3.md", "@4.md");
        write(&repo, "docs/4.md", "x".repeat(400));
        assert_ok(
            &check(&sandbox, &repo),
            "ok: CLAUDE.md 109 tokens with 4 imports (limit 4,000, estimated)",
        );
        write(&repo, "docs/4.md", "@5.md @1.md");
        write(&repo, "docs/5.md", "x".repeat(400));
        // Two entry files with the same long chain give one note.
        write(&repo, "GEMINI.md", "@docs/1.md");
        assert_findings(
            &check(&sandbox, &repo),
            &[
                "warning: docs/4.md imports @5.md, which is not counted: it is 5 imports away from \
               CLAUDE.md, and agents follow only 4. Import it from a file nearer to that one if \
               agents need it. Otherwise, put backticks around its path.",
            ],
            "ok: CLAUDE.md 12 tokens with 4 imports, GEMINI.md 12 tokens with 4 imports \
             (limit 4,000, estimated)",
        );
    }

    /// E-021. Whichever route comes first, the short one decides how much
    /// further to go.
    #[test]
    fn the_shortest_route_to_a_file_counts() {
        for imports in ["@1.md @4.md", "@4.md @1.md"] {
            let sandbox = Sandbox::new();
            let repo = sandbox.repo("repo");
            write(&repo, "CLAUDE.md", imports);
            for step in 1..7 {
                write(&repo, format!("{step}.md"), format!("@{}.md", step + 1));
            }
            write(&repo, "7.md", "x".repeat(400));
            assert_ok(
                &check(&sandbox, &repo),
                "ok: CLAUDE.md 115 tokens with 7 imports (limit 4,000, estimated)",
            );
        }
    }

    /// E-022.
    #[test]
    fn code_and_comments_are_not_searched() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, "big.md", "x".repeat(20_000));
        write(
            &repo,
            "CLAUDE.md",
            "`@big.md`\n<!-- @big.md -->\n\n    @big.md\n\n```\n@big.md\n@gone.md\n",
        );
        assert_ok(
            &check(&sandbox, &repo),
            "ok: CLAUDE.md 16 tokens (limit 4,000, estimated)",
        );
    }

    /// E-023.
    #[test]
    fn mentions_are_not_broken_imports() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, "docs/a.md", "x".repeat(400));
        let long = format!(
            "@{} @{}.md @{}",
            "x".repeat(300),
            "y".repeat(300),
            "z/".repeat(3_000)
        );
        let mentions = "Ask @alice, @bob. Mail me@example.md or \"@docs/a.md\". Use \
                        @scope/name @types/node@18 @Override @media, @/components/Button \
                        @docs @docs/ @. @.. @... @/ @~ @~/ @ @@ @# @a\\b @gone.txt @nul\0.md";
        write(&repo, "AGENTS.md", format!("{mentions}\n{long}\n"));
        let run = check(&sandbox, &repo);
        assert!(run.stdout.starts_with("ok: AGENTS.md 1,"), "{run:?}");
        assert!(!run.stdout.contains("import"), "{run:?}");
    }

    /// E-023.
    #[test]
    fn globs_placeholders_and_aliases_are_not_broken_imports() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(
            &repo,
            "AGENTS.md",
            "@src/**/*.md @<name>.md @docs/<name>.md @docs/{a,b}.md @../*.md @../{a,b} @/x/*.md \
             @~/*.md @~/.claude/*.md @sub\\*.md @~/x @~/components/Button @~/...",
        );
        assert_ok(
            &check(&sandbox, &repo),
            "ok: AGENTS.md 38 tokens (limit 4,000, estimated)",
        );
        // A file may still have such a name.
        write(&repo, "docs/{a,b}.md", "x".repeat(400));
        assert_ok(
            &check(&sandbox, &repo),
            "ok: AGENTS.md 138 tokens with 1 import (limit 4,000, estimated)",
        );
    }

    #[test]
    fn a_missing_file_inside_the_repository_is_missing_however_it_is_written() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        let absolute = repo.join("docs/gone.md").display().to_string();
        let absolute = absolute.replace('\\', "/").replace(' ', "\\ ");
        let imports = ["GONE.MD", "../repo/gone.md", &absolute];
        write(&repo, "AGENTS.md", format!("@{}\n", imports.join("\n@")));
        let run = check(&sandbox, &repo);
        for (line, import) in run.stdout.lines().zip(imports) {
            let expected = format!(
                "warning: AGENTS.md imports @{import}, which is not counted: the file does not exist."
            );
            assert!(line.starts_with(&expected), "{line:?}");
        }
        assert_eq!(run.stdout.lines().count(), 4, "{run:?}");
    }

    #[test]
    fn a_missing_markdown_file_is_a_warning() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, "docs/a.md", "see @gone.md, @gone.md and @sub\\b.md");
        // A shared file is only reported on once.
        write(&repo, "AGENTS.md", "@docs/a.md");
        write(&repo, "CLAUDE.md", "@docs/a.md");
        assert_findings(
            &check(&sandbox, &repo),
            &[
                "warning: docs/a.md imports @gone.md, which is not counted: the file does not exist. \
                 Correct the path, or put backticks around it if it is not an import.",
                "warning: docs/a.md imports @sub\\b.md, which is not counted: agents do not follow a path \
                 with a backslash, except before a space. Use forward slashes.",
            ],
            "ok: AGENTS.md 12 tokens with 1 import, CLAUDE.md 12 tokens with 1 import \
             (limit 4,000, estimated)",
        );
    }

    #[test]
    fn notes_are_shown_when_the_check_fails_too() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(
            &repo,
            "AGENTS.md",
            format!("@gone.md {}", "x".repeat(20_000)),
        );
        let run = check(&sandbox, &repo);
        assert_problem(&run, &["error: AGENTS.md is 5,003 tokens"]);
        let lines: Vec<_> = run.stdout.lines().collect();
        assert!(lines[1].starts_with("warning: AGENTS.md imports @gone.md"));
        assert_eq!(lines[2..], ["failed: 1 problem"]);
    }

    /// E-024.
    #[test]
    fn files_outside_the_repository_are_named_but_not_read() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        for path in ["home/a.md", "outside/a.md", "repo-outside/a.md"] {
            write(&sandbox.path(""), path, "x".repeat(400));
        }
        let absolute = sandbox.path("outside/a.md").display().to_string();
        let absolute = absolute.replace('\\', "/");
        let imports = [
            "~/a.md",
            "~/.config/rules",
            "../outside/a.md",
            "../repo-outside/a.md",
            "../gone",
            "/gone.md",
            &absolute,
        ];
        write(&repo, "AGENTS.md", format!("@{}\n", imports.join("\n@")));
        let run = check(&sandbox, &repo);
        let lines: Vec<_> = run.stdout.lines().collect();
        assert_eq!(lines.len(), imports.len() + 1, "{run:?}");
        for (line, import) in lines.iter().zip(imports) {
            let expected =
                format!("note: AGENTS.md imports @{import}, which is not counted: it is ");
            assert!(line.starts_with(&expected), "{line:?}");
            let place = if import.starts_with('~') {
                "in the home folder"
            } else {
                "outside this repository"
            };
            assert!(line.contains(place), "{line:?}");
            // No absolute path leads to a place inside the repository.
            let advice = "If the file should be inside this repository, correct the path.";
            assert_eq!(line.contains(advice), import.starts_with(".."), "{line:?}");
        }
        assert!(!run.stdout.contains("tokens with"), "{run:?}");
        assert_eq!(run.code, Some(0));
    }

    /// E-025.
    #[test]
    fn a_path_may_have_escaped_spaces_and_non_english_characters() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, "Design Docs/日本 é.md", "x".repeat(400));
        write(&repo, "CLAUDE.md", r"@Design\ Docs/日本\ é.md");
        assert_ok(
            &check(&sandbox, &repo),
            "ok: CLAUDE.md 106 tokens with 1 import (limit 4,000, estimated)",
        );
        write(
            &repo,
            "CLAUDE.md",
            r"@Design\ Docs/no\ file.md @Design Docs/日本 é.md",
        );
        let run = check(&sandbox, &repo);
        assert!(
            run.stdout.contains(r"imports @Design\ Docs/no\ file.md,"),
            "{run:?}"
        );
        assert!(
            run.stdout
                .ends_with("ok: CLAUDE.md 12 tokens (limit 4,000, estimated)\n")
        );
    }

    #[test]
    fn a_folder_is_ignored_and_other_text_files_count() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, "docs/a.md", "text");
        write(&repo, "package.json", "x".repeat(400));
        write(&repo, "Makefile", "x".repeat(40));
        write(&repo, "src/__init__.py", "x".repeat(4));
        write(
            &repo,
            "CLAUDE.md",
            "@docs @package.json. @src/__init__.py (or @Makefile)",
        );
        assert_ok(
            &check(&sandbox, &repo),
            "ok: CLAUDE.md 124 tokens with 3 imports (limit 4,000, estimated)",
        );
    }

    /// E-002.
    #[test]
    fn a_binary_file_is_not_counted() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, "docs/logo.png", b"\x89PNG\0\0\0@gone.md");
        write(&repo, "CLAUDE.md", "@docs/logo.png");
        assert_findings(
            &check(&sandbox, &repo),
            &[
                "note: CLAUDE.md imports @docs/logo.png, which is not counted: it is a binary file. \
               Remove the @ to only mention it.",
            ],
            "ok: CLAUDE.md 4 tokens (limit 4,000, estimated)",
        );
    }

    /// Agents load what is on disk, whatever Git makes of it.
    #[test]
    fn a_file_that_git_ignores_is_counted() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, ".gitignore", "local.md\n");
        write(&repo, "local.md", "x".repeat(400));
        write(&repo, "CLAUDE.md", "@local.md");
        assert_ok(
            &check(&sandbox, &repo),
            "ok: CLAUDE.md 103 tokens with 1 import (limit 4,000, estimated)",
        );
    }

    const IGNORED: &str = "which is not counted: the file does not exist here, and Git ignores \
                           it. It may exist on other machines, where agents load more than the \
                           size shown.";

    /// E-061. A personal file, such as CLAUDE.local.md, is often ignored.
    #[test]
    fn a_missing_file_that_git_ignores_is_a_note() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(
            &repo,
            ".gitignore",
            "*.local.md\n!keep.local.md\n/private/\n",
        );
        write(&repo, "sub/.gitignore", "/here.md\n");
        let imports = "@a.local.md @keep.local.md @sub/here.md @here.md @private/x/y.md \
                       @../repo/b.local.md";
        write(&repo, "AGENTS.md", imports);
        let absolute = repo.join("c.local.md").display().to_string();
        let absolute = absolute.replace('\\', "/").replace(' ', "\\ ");
        // The same text is about another file here.
        write(&repo, "sub/CLAUDE.md", format!("@here.md @{absolute}"));
        let note = |file: &str, import: &str| format!("note: {file} imports @{import}, {IGNORED}");
        let expected = [
            note("AGENTS.md", "a.local.md"),
            note("AGENTS.md", "sub/here.md"),
            note("AGENTS.md", "private/x/y.md"),
            note("AGENTS.md", "../repo/b.local.md"),
            note("sub/CLAUDE.md", "here.md"),
            note("sub/CLAUDE.md", &absolute),
        ];
        // Git takes a path from the folder that it runs in, unless told not to.
        for folder in [&repo, &repo.join("sub")] {
            let run = check(&sandbox, folder);
            let lines: Vec<_> = run.stdout.lines().collect();
            assert!(lines[0].starts_with("warning: AGENTS.md imports @keep.local.md,"));
            assert!(lines[1].starts_with("warning: AGENTS.md imports @here.md,"));
            assert_eq!(lines[2..8], expected);
            assert_eq!(lines.len(), 9, "{run:?}");
        }
    }

    /// Git is asked only about the missing ones, so its answers must not be taken
    /// for any other.
    #[test]
    fn each_missing_file_gets_its_own_answer_from_git() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, ".gitignore", "*.local.md\n");
        write(&repo, "AGENTS.md", "@gone.md @~/home.md @a.local.md");
        let run = check(&sandbox, &repo);
        let lines: Vec<_> = run.stdout.lines().collect();
        assert!(lines[0].starts_with("warning: AGENTS.md imports @gone.md,"));
        assert!(lines[1].starts_with("note: AGENTS.md imports @~/home.md,"));
        assert_eq!(
            lines[2],
            format!("note: AGENTS.md imports @a.local.md, {IGNORED}")
        );
    }

    /// Git ignores no file that it tracks, so it must be on other machines.
    #[test]
    fn a_missing_file_that_git_tracks_is_a_warning() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, "a.local.md", "x");
        write(&repo, "AGENTS.md", "@a.local.md @b.local.md");
        sandbox.commit(&repo);
        fs::remove_file(repo.join("a.local.md")).unwrap();
        write(&repo, ".gitignore", "*.local.md");
        let run = check(&sandbox, &repo);
        let lines: Vec<_> = run.stdout.lines().collect();
        assert!(lines[0].starts_with("warning: AGENTS.md imports @a.local.md,"));
        assert_eq!(
            lines[1],
            format!("note: AGENTS.md imports @b.local.md, {IGNORED}")
        );
    }

    /// Git gives special meanings to some of these, and stops at a path in a
    /// submodule. One of them must not change the answer for the rest.
    #[test]
    fn odd_paths_do_not_stop_git_from_answering() {
        let sandbox = Sandbox::new();
        let library = sandbox.repo("library");
        write(&library, "a.md", "x");
        sandbox.commit(&library);
        let repo = sandbox.repo("repo");
        let allow = ["-c", "protocol.file.allow=always"];
        let add = ["submodule", "--quiet", "add", "../library", "module"];
        sandbox.git(&repo, &[&allow[..], &add[..]].concat());
        write(&repo, ".gitignore", "*.local.md\n");
        let imports = [
            "module/x.md",
            ":x.md",
            "!x.md",
            ":(top)x.md",
            ".git/x.md",
            "a.md/x.md",
            "[a/x.md",
            "\"x.md",
            ":a.local.md",
            "!a.local.md",
            ":(bad)a.local.md",
            "#a.local.md",
            "-a.local.md",
            "[a]b.local.md",
            "a\\ b.local.md",
            "日本.local.md",
            "last.local.md",
        ];
        write(&repo, "AGENTS.md", format!("@{}\n", imports.join("\n@")));
        let mut command = sandbox.loadline(&repo, &["check"]);
        // Someone may have set these for their own commands.
        let run = run(command
            .env("GIT_ICASE_PATHSPECS", "1")
            .env("GIT_GLOB_PATHSPECS", "1"));
        for import in imports {
            let (severity, reason) = if import.ends_with(".local.md") {
                ("note", IGNORED)
            } else {
                ("warning", "which is not counted: the file does not exist.")
            };
            let expected = format!("{severity}: AGENTS.md imports @{import}, {reason}");
            assert!(run.stdout.contains(&expected), "{expected:?}: {run:?}");
        }
    }

    /// Git would wait for somebody to read its answers, while Loadline waited
    /// for it to read the questions. The answers are far longer than a pipe holds.
    #[test]
    fn git_is_asked_once_about_many_files() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, ".gitignore", "/gone/\n");
        let imports = (0..20_000).map(|number| format!("@gone/folder/{number}.md\n"));
        write(&repo, "AGENTS.md", imports.collect::<String>());
        let trace = sandbox.path("trace");
        let run = run(sandbox.loadline(&repo, &["check"]).env("GIT_TRACE", &trace));
        assert!(
            run.stdout
                .contains("note: 19,990 more of the kind import-ignored.")
        );
        assert!(!run.stdout.contains("warning:"), "{run:?}");
        let trace = fs::read_to_string(trace).unwrap();
        assert_eq!(trace.matches("git check-ignore").count(), 1, "{trace}");

        // Nothing is missing, so there is nothing to ask.
        write(&repo, "AGENTS.md", "x");
        let trace = sandbox.path("other-trace");
        super::run(sandbox.loadline(&repo, &["check"]).env("GIT_TRACE", &trace));
        assert!(!fs::read_to_string(trace).unwrap().contains("check-ignore"));
    }

    /// Copilot's documentation says nothing about imports.
    #[test]
    fn copilot_instructions_do_not_import() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, ".github/a.md", "x".repeat(400));
        write(&repo, ".github/copilot-instructions.md", "@a.md @gone.md");
        assert_ok(
            &check(&sandbox, &repo),
            "ok: .github/copilot-instructions.md 4 tokens (limit 4,000, estimated)",
        );
    }

    /// E-006.
    #[test]
    fn imports_cannot_break_the_report() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, "AGENTS.md", "@a\x1b[31m\u{202e}b.md");
        let run = check(&sandbox, &repo);
        assert!(
            run.stdout.contains(r"imports @a\u{1b}[31m\u{202e}b.md,"),
            "{run:?}"
        );
        assert!(!run.stdout.contains(['\x1b', '\u{202e}']), "{run:?}");
    }

    /// E-001.
    #[test]
    fn line_endings_and_a_byte_order_mark_do_not_hide_imports() {
        let sandbox = Sandbox::new();
        let repo = sandbox.repo("repo");
        write(&repo, "AGENTS.md", "\u{feff}@a.md\r\n@b.md\r\n");
        write(&repo, "a.md", "x".repeat(40));
        write(&repo, "b.md", "x".repeat(400));
        assert_ok(
            &check(&sandbox, &repo),
            "ok: AGENTS.md 113 tokens with 2 imports (limit 4,000, estimated)",
        );
    }

    /// Creating symlinks on Windows needs a privilege that a user may not have.
    #[cfg(unix)]
    mod with_symlinks {
        use super::*;
        use std::os::unix::fs::symlink;

        /// The file that contains the import is the real one.
        #[test]
        fn paths_are_relative_to_the_target_of_a_link() {
            let sandbox = Sandbox::new();
            let repo = sandbox.repo("repo");
            write(&repo, "docs/agents.md", "@a.md @gone.md");
            write(&repo, "docs/a.md", "x".repeat(400));
            write(&repo, "a.md", "x".repeat(20_000));
            symlink("docs/agents.md", repo.join("CLAUDE.md")).unwrap();
            let run = check(&sandbox, &repo);
            assert!(
                run.stdout
                    .starts_with("warning: docs/agents.md imports @gone.md,"),
                "{run:?}"
            );
            assert!(
                run.stdout
                    .contains("ok: CLAUDE.md 104 tokens with 1 import"),
                "{run:?}"
            );
        }

        #[test]
        fn a_file_and_a_link_to_it_count_once() {
            let sandbox = Sandbox::new();
            let repo = sandbox.repo("repo");
            write(&repo, "AGENTS.md", "x".repeat(400));
            write(&repo, "docs/rules.md", "@../AGENTS.md @../CLAUDE.md");
            symlink("AGENTS.md", repo.join("CLAUDE.md")).unwrap();
            symlink("docs", repo.join("linked")).unwrap();
            write(
                &repo,
                "GEMINI.md",
                "@CLAUDE.md @AGENTS.md @linked/rules.md @docs/rules.md",
            );
            assert_ok(
                &check(&sandbox, &repo),
                "ok: GEMINI.md 121 tokens with 2 imports, AGENTS.md 100 tokens, \
                 CLAUDE.md 100 tokens (limit 4,000, estimated)",
            );
        }

        /// Git refuses to look beyond a symlink, so it is asked about the real
        /// path. The import still names the file as it is written.
        #[test]
        fn a_missing_file_beyond_a_link_may_be_ignored() {
            let sandbox = Sandbox::new();
            let repo = sandbox.repo("repo");
            write(&repo, "docs/.gitignore", "local.md\n");
            symlink("docs", repo.join("linked")).unwrap();
            write(
                &repo,
                "AGENTS.md",
                "@linked/local.md @linked/gone.md @local.md",
            );
            let run = check(&sandbox, &repo);
            let lines: Vec<_> = run.stdout.lines().collect();
            assert!(lines[0].starts_with("warning: AGENTS.md imports @linked/gone.md,"));
            assert!(lines[1].starts_with("warning: AGENTS.md imports @local.md,"));
            let expected = format!("note: AGENTS.md imports @linked/local.md, {IGNORED}");
            assert_eq!(lines[2], expected);
        }

        /// E-007. The folder has a name that is not valid Unicode, which other
        /// platforms do not allow.
        #[cfg(target_os = "linux")]
        #[test]
        fn a_missing_file_in_a_folder_with_any_bytes_may_be_ignored() {
            use std::os::unix::ffi::OsStrExt;

            let sandbox = Sandbox::new();
            let repo = sandbox.repo("repo");
            let folder = Path::new(std::ffi::OsStr::from_bytes(b"caf\xe9\n"));
            write(&repo, folder.join(".gitignore"), "local.md\n");
            write(&repo, folder.join("AGENTS.md"), "@local.md");
            let run = check(&sandbox, &repo);
            assert!(run.stdout.starts_with("note: "), "{run:?}");
            assert!(run.stdout.contains(IGNORED), "{run:?}");
        }

        /// E-004 and E-024.
        #[test]
        fn links_that_lead_nowhere_or_outside_are_named() {
            let sandbox = Sandbox::new();
            let repo = sandbox.repo("repo");
            fs::write(sandbox.path("secret.txt"), "x".repeat(400)).unwrap();
            symlink("../secret.txt", repo.join("out")).unwrap();
            symlink("gone", repo.join("broken")).unwrap();
            symlink("loop", repo.join("loop")).unwrap();
            let _socket = std::os::unix::net::UnixListener::bind(repo.join("socket")).unwrap();
            write(&repo, "AGENTS.md", "@out @broken @loop @socket");
            let run = check(&sandbox, &repo);
            let lines: Vec<_> = run.stdout.lines().collect();
            for (line, expected) in lines.iter().zip([
                "imports @broken, which is not counted: it leads to a symlink whose target",
                "imports @loop, which is not counted: it cannot be read",
                "imports @socket, which is not counted: it is not a regular file",
                "imports @out, which is not counted: it is outside this repository",
                "ok: AGENTS.md 7 tokens (limit 4,000, estimated)",
            ]) {
                assert!(line.contains(expected), "{line:?}");
            }
            assert_eq!(lines.len(), 5, "{run:?}");
        }
    }
}
