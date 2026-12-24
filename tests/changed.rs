//! Which files count as changed on this branch, in temporary repositories.

mod common;

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

use common::{Sandbox, assert_failure, check, run, write};

/// What `context --changed` found.
#[derive(Debug)]
struct Changes {
    compared_with: String,
    paths: Vec<String>,
    /// What could not be compared.
    gaps: Vec<String>,
}

fn changed(sandbox: &Sandbox, folder: &Path) -> Changes {
    changed_by(&mut sandbox.loadline(folder, &["context", "--changed"]))
}

/// The only function that knows how the command prints its result. The limit is high
/// enough for every path and gap.
#[track_caller]
fn changed_by(command: &mut Command) -> Changes {
    let run = run(command.args(["--json", "--limit=1000000"]));
    assert_eq!((run.code, run.stderr.as_str()), (Some(0), ""), "{run:?}");
    let is_unsafe = |letter: char| letter.is_control() && letter != '\n';
    assert!(!run.stdout.contains(is_unsafe), "{run:?}");
    assert_eq!(run.stdout.lines().count(), 1, "{run:?}");
    let json: serde_json::Value = serde_json::from_str(&run.stdout).unwrap();
    assert_eq!(json["cut"], serde_json::json!({}), "{run:?}");
    let texts = |name: &str| {
        let list = json[name].as_array().unwrap().iter();
        list.map(|text| text.as_str().unwrap().to_owned()).collect()
    };
    Changes {
        compared_with: json["compared_with"].as_str().unwrap().to_owned(),
        paths: texts("changed_paths"),
        gaps: texts("gaps"),
    }
}

/// Asserts what was compared, that these are all the paths, and no gaps.
#[track_caller]
fn assert_changed(changes: &Changes, compared_with: &str, paths: &[&str]) {
    assert_changed_except(changes, compared_with, paths, &[]);
}

/// The same with these gaps, in full.
#[track_caller]
fn assert_changed_except(changes: &Changes, compared_with: &str, paths: &[&str], gaps: &[&str]) {
    assert!(
        changes.compared_with.contains(compared_with),
        "{compared_with:?} is not in {changes:?}"
    );
    assert_eq!(changes.paths, paths, "{changes:?}");
    assert_eq!(changes.gaps, gaps, "{changes:?}");
}

#[track_caller]
fn assert_gaps(changes: &Changes, expected: &[&str]) {
    for text in expected {
        let is_named = changes.gaps.iter().any(|gap| gap.contains(text));
        assert!(is_named, "{text:?} is not in {changes:?}");
    }
}

/// The Git commands that the gaps advise, as arguments, with `<...>` filled in.
fn advice(changes: &Changes, filled_in: &str) -> Vec<Vec<String>> {
    let quoted = changes.gaps.iter().flat_map(|gap| gap.split('`'));
    let commands = quoted.filter_map(|text| text.strip_prefix("git "));
    let fill_in = |word: &str| {
        let word = if word.starts_with('<') {
            filled_in
        } else {
            word
        };
        word.to_owned()
    };
    commands
        .map(|command| command.split(' ').map(fill_in).collect())
        .collect()
}

fn follow(sandbox: &Sandbox, repo: &Path, advice: &[Vec<String>]) {
    for command in advice {
        let command: Vec<_> = command.iter().map(String::as_str).collect();
        sandbox.git(repo, &command);
    }
}

/// A repository whose first branch has this name, whatever Git's default is.
fn repo_on(sandbox: &Sandbox, name: &str, branch: &str) -> PathBuf {
    let repo = sandbox.repo(name);
    let head = format!("refs/heads/{branch}");
    sandbox.git(&repo, &["symbolic-ref", "HEAD", &head]);
    repo
}

fn commit_file(sandbox: &Sandbox, repo: &Path, path: &str) {
    write(repo, path, format!("{path}\n"));
    sandbox.commit(repo);
}

/// A clone at `repo`, on a new branch `feature`. Its `origin` has this default
/// branch, with `base.md` and `other.md`.
fn clone_of(sandbox: &Sandbox, default: &str) -> PathBuf {
    let origin = repo_on(sandbox, "origin", default);
    write(&origin, "base.md", "base\n");
    commit_file(sandbox, &origin, "other.md");
    sandbox.git(&origin, &["clone", "--quiet", "../origin", "../repo"]);
    let repo = sandbox.path("repo");
    sandbox.git(&repo, &["checkout", "--quiet", "-b", "feature"]);
    repo
}

/// Gives the branch new commits upstream, which the clone fetches.
fn move_default_branch(sandbox: &Sandbox, remote: &str, path: &str) {
    commit_file(sandbox, &sandbox.path(remote), path);
    sandbox.git(&sandbox.path("repo"), &["fetch", "--quiet", remote]);
}

#[test]
fn every_kind_of_change_is_listed_once() {
    let sandbox = Sandbox::new();
    let origin = repo_on(&sandbox, "origin", "main");
    for name in [
        "same",
        "old-name",
        "gone",
        "gone-staged",
        "gone-on-disk",
        "staged",
    ] {
        write(&origin, format!("{name}.md"), format!("{name}\n"));
    }
    write(&origin, "on-disk.md", "text\n");
    write(&origin, "untracked-again.md", "text\n");
    write(&origin, "reverted.md", "text\n");
    write(&origin, ".gitignore", "*.tmp\n");
    sandbox.commit(&origin);
    sandbox.git(&origin, &["clone", "--quiet", "../origin", "../repo"]);
    let repo = sandbox.path("repo");
    sandbox.git(&repo, &["checkout", "--quiet", "-b", "feature"]);

    write(&repo, "committed.md", "new\n");
    write(&repo, "reverted.md", "changed\n");
    sandbox.git(&repo, &["mv", "old-name.md", "new-name.md"]);
    sandbox.git(&repo, &["rm", "--quiet", "gone.md"]);
    sandbox.commit(&repo);
    move_default_branch(&sandbox, "origin", "only-on-main.md");

    write(&repo, "staged.md", "changed\n");
    // Changed on this branch, but the same again as when it began.
    write(&repo, "reverted.md", "text\n");
    write(&repo, "added.md", "new\n");
    sandbox.git(&repo, &["add", "staged.md", "added.md", "reverted.md"]);
    sandbox.git(&repo, &["rm", "--quiet", "gone-staged.md"]);
    sandbox.git(&repo, &["rm", "--quiet", "--cached", "untracked-again.md"]);
    write(&repo, "on-disk.md", "changed, and longer\n");
    write(&repo, "committed.md", "new, and longer\n");
    fs::remove_file(repo.join("gone-on-disk.md")).unwrap();
    write(&repo, "docs/untracked.md", "new\n");
    write(&repo, "ignored.tmp", "new\n");
    write(&repo, "intended.md", "");
    sandbox.git(&repo, &["add", "--intent-to-add", "intended.md"]);

    let expected = [
        "added.md",
        "committed.md",
        "docs/untracked.md",
        "gone-on-disk.md",
        "gone-staged.md",
        "gone.md",
        "intended.md",
        "new-name.md",
        "old-name.md",
        "on-disk.md",
        "staged.md",
        "untracked-again.md",
    ];
    let changes = changed(&sandbox, &repo);
    let base = sandbox.git(&repo, &["rev-parse", "feature~1"]);
    let compared_with = format!("{}, the last commit shared with origin/main", &base[..10]);
    assert_changed(&changes, &compared_with, &expected);

    // The same from a subfolder, even if Git is set to print paths from there.
    sandbox.git(&repo, &["config", "diff.relative", "true"]);
    let changes = changed(&sandbox, &repo.join("docs"));
    assert_changed(&changes, &compared_with, &expected);

    // E-019. The same in a hook, which may have an index of its own.
    for (folder, git_dir) in [
        (repo.clone(), ".git".into()),
        (repo.join("docs"), repo.join(".git")),
    ] {
        let mut hook = sandbox.loadline(&folder, &["context", "--changed"]);
        hook.env("GIT_DIR", git_dir)
            .env("GIT_INDEX_FILE", sandbox.path("other-index"));
        assert_changed(&changed_by(&mut hook), &compared_with, &expected);
    }
}

/// A change that keeps the size, straight after Git wrote the index, can only be
/// seen in the contents.
#[test]
fn a_change_of_the_same_size_is_found_straight_away() {
    let sandbox = Sandbox::new();
    let repo = clone_of(&sandbox, "main");
    // As if both happened between two ticks of the clock.
    let file = repo.join("base.md");
    set_time(&file, 2 * OLD);
    sandbox.git(&repo, &["add", "base.md"]);
    write(&repo, "base.md", "bace\n");
    set_time(&file, 2 * OLD);
    sandbox.git(&repo, &["config", "core.trustctime", "false"]);
    make_index_old(&repo);
    assert_changed(&changed(&sandbox, &repo), "origin/main", &["base.md"]);
}

mod default_branch {
    use super::*;

    #[test]
    fn the_head_of_the_remote_is_preferred_to_usual_names() {
        let sandbox = Sandbox::new();
        let repo = clone_of(&sandbox, "development");
        sandbox.git(&sandbox.path("origin"), &["branch", "main"]);
        move_default_branch(&sandbox, "origin", "later.md");
        sandbox.git(&repo, &["reset", "--quiet", "--hard", "origin/development"]);
        commit_file(&sandbox, &repo, "new.md");
        // From main, later.md would have been listed too.
        assert_changed(&changed(&sandbox, &repo), "origin/development", &["new.md"]);
    }

    /// `git init` and `git fetch`, as GitHub's checkout action uses, record no
    /// HEAD before Git 2.48. Later, it leads nowhere if the branch was renamed.
    #[test]
    fn usual_names_are_used_if_the_head_is_absent_or_leads_nowhere() {
        for default in ["main", "master", "trunk"] {
            let sandbox = Sandbox::new();
            let repo = clone_of(&sandbox, default);
            commit_file(&sandbox, &repo, "new.md");
            let expected = format!("shared with origin/{default}");
            let head = "refs/remotes/origin/HEAD";
            sandbox.git(&repo, &["symbolic-ref", head, "refs/remotes/origin/gone"]);
            assert_changed(&changed(&sandbox, &repo), &expected, &["new.md"]);
            sandbox.git(&repo, &["symbolic-ref", "--delete", head]);
            assert_changed(&changed(&sandbox, &repo), &expected, &["new.md"]);
        }
    }

    /// The commits on local main have not been pushed, so a pull request would
    /// contain them.
    #[test]
    fn a_local_branch_ahead_of_the_remote_hides_nothing() {
        let sandbox = Sandbox::new();
        let repo = clone_of(&sandbox, "main");
        commit_file(&sandbox, &repo, "first.md");
        sandbox.git(&repo, &["branch", "--force", "main", "HEAD"]);
        commit_file(&sandbox, &repo, "second.md");
        let expected = ["first.md", "second.md"];
        assert_changed(&changed(&sandbox, &repo), "origin/main", &expected);
    }

    #[test]
    fn on_the_default_branch_the_commits_not_pushed_count() {
        let sandbox = Sandbox::new();
        let repo = clone_of(&sandbox, "main");
        sandbox.git(&repo, &["checkout", "--quiet", "main"]);
        assert_changed(&changed(&sandbox, &repo), "origin/main", &[]);
        commit_file(&sandbox, &repo, "new.md");
        write(&repo, "untracked.md", "new");
        let expected = ["new.md", "untracked.md"];
        assert_changed(&changed(&sandbox, &repo), "origin/main", &expected);
    }

    #[test]
    fn a_detached_head_is_compared_like_a_branch() {
        let sandbox = Sandbox::new();
        let repo = clone_of(&sandbox, "main");
        commit_file(&sandbox, &repo, "new.md");
        sandbox.git(&repo, &["checkout", "--quiet", "--detach"]);
        sandbox.git(&repo, &["branch", "--quiet", "-D", "feature"]);
        assert_changed(&changed(&sandbox, &repo), "origin/main", &["new.md"]);
    }

    #[test]
    fn without_a_remote_the_local_branch_is_used() {
        let sandbox = Sandbox::new();
        let repo = repo_on(&sandbox, "repo", "master");
        commit_file(&sandbox, &repo, "base.md");
        write(&repo, "untracked.md", "new");
        let last = "the last commit, because master is the default branch";
        assert_changed(&changed(&sandbox, &repo), last, &["untracked.md"]);

        sandbox.git(&repo, &["checkout", "--quiet", "-b", "feature"]);
        commit_file(&sandbox, &repo, "new.md");
        let expected = ["new.md", "untracked.md"];
        assert_changed(&changed(&sandbox, &repo), "shared with master", &expected);
    }

    #[test]
    fn a_remote_may_have_any_name() {
        let sandbox = Sandbox::new();
        let repo = clone_of(&sandbox, "development");
        commit_file(&sandbox, &repo, "new.md");
        sandbox.git(&repo, &["remote", "remove", "origin"]);
        // Must not be preferred, because it is not on the remote.
        sandbox.git(&repo, &["branch", "main"]);
        for name in ["company", "team/company"] {
            sandbox.git(&repo, &["remote", "add", name, "../origin"]);
            sandbox.git(&repo, &["fetch", "--quiet", name]);
            sandbox.git(&repo, &["remote", "set-head", name, "development"]);
            let expected = format!("shared with {name}/development");
            assert_changed(&changed(&sandbox, &repo), &expected, &["new.md"]);
            sandbox.git(&repo, &["remote", "remove", name]);
        }
    }

    /// The main branch of a fork often stays behind, and then nothing is missed.
    #[test]
    fn in_a_fork_the_nearer_of_origin_and_upstream_is_used() {
        let sandbox = Sandbox::new();
        let repo = clone_of(&sandbox, "main");
        sandbox.git(&repo, &["clone", "--quiet", "../origin", "../upstream"]);
        sandbox.git(&repo, &["remote", "add", "upstream", "../upstream"]);
        move_default_branch(&sandbox, "upstream", "later.md");
        sandbox.git(&repo, &["reset", "--quiet", "--hard", "upstream/main"]);
        commit_file(&sandbox, &repo, "new.md");
        let nearer = "shared with upstream/main";
        assert_changed(&changed(&sandbox, &repo), nearer, &["new.md"]);

        // Work was pushed to the fork's own main, so upstream lacks it.
        let origin = ["update-ref", "refs/remotes/origin/main"];
        let upstream = ["update-ref", "refs/remotes/upstream/main"];
        sandbox.git(&repo, &[&origin[..], &["HEAD~1"]].concat());
        sandbox.git(&repo, &[&upstream[..], &["HEAD~2"]].concat());
        assert_nearer(&changed(&sandbox, &repo), "origin/main", "upstream/main");

        sandbox.git(&repo, &[&upstream[..], &["HEAD~1"]].concat());
        let both = "shared with origin/main and upstream/main";
        assert_changed(&changed(&sandbox, &repo), both, &["new.md"]);

        // The fork's main is behind, but it also has a commit of its own.
        sandbox.git(&repo, &["checkout", "--quiet", "--detach", "HEAD~2"]);
        commit_file(&sandbox, &repo, "only-in-the-fork.md");
        sandbox.git(&repo, &[&origin[..], &["HEAD"]].concat());
        sandbox.git(&repo, &["checkout", "--quiet", "feature"]);
        assert_nearer(&changed(&sandbox, &repo), "upstream/main", "origin/main");
    }

    #[track_caller]
    fn assert_nearer(changes: &Changes, nearer: &str, other: &str) {
        let (commit, shared) = changes.compared_with.split_once(", ").unwrap();
        assert_eq!(shared, format!("the last commit shared with {nearer}"));
        assert_eq!(changes.paths, ["new.md"]);
        let lacks = format!("Commit {commit} is not in {other}, which shares at most an older one");
        assert_gaps(changes, &[&lacks]);
        assert_eq!(changes.gaps.len(), 1, "{changes:?}");
    }

    /// As after a crash. The local branch may have commits that were not pushed.
    #[test]
    fn a_remote_branch_that_git_cannot_read_is_named() {
        let sandbox = Sandbox::new();
        let repo = clone_of(&sandbox, "main");
        sandbox.git(&repo, &["remote", "set-head", "origin", "--delete"]);
        commit_file(&sandbox, &repo, "first.md");
        sandbox.git(&repo, &["branch", "--force", "main", "HEAD"]);
        commit_file(&sandbox, &repo, "second.md");
        sandbox.git(&repo, &["pack-refs", "--all"]);
        write(&repo, ".git/refs/remotes/origin/main", "");
        let changes = changed(&sandbox, &repo);
        assert!(changes.compared_with.ends_with("shared with main"));
        assert_eq!(changes.paths, ["second.md"]);
        assert_gaps(&changes, &["The wrong branch", "refs/remotes/origin/main"]);
    }

    #[test]
    fn it_is_said_if_git_cannot_list_the_branches() {
        let sandbox = Sandbox::new();
        let repo = clone_of(&sandbox, "main");
        sandbox.git(&repo, &["pack-refs", "--all"]);
        // Keeps this branch in a file of its own, so that Git finds its commit.
        commit_file(&sandbox, &repo, "new.md");
        let packed = repo.join(".git/packed-refs");
        let refs = fs::read_to_string(&packed).unwrap();
        fs::write(packed, format!("{refs}damaged\n")).unwrap();
        write(&repo, "base.md", "changed since");
        let changes = changed(&sandbox, &repo);
        assert!(changes.paths.contains(&"base.md".to_owned()), "{changes:?}");
        assert_gaps(&changes, &["Git could not list the branches: "]);
    }

    #[test]
    fn a_tag_or_an_odd_branch_is_not_mistaken_for_the_default_branch() {
        let sandbox = Sandbox::new();
        let repo = clone_of(&sandbox, "main");
        commit_file(&sandbox, &repo, "new.md");
        let head = sandbox.git(&repo, &["rev-parse", "HEAD"]);
        for name in [
            "refs/tags/main",
            "refs/tags/origin/main",
            "refs/tags/HEAD",
            "refs/heads/origin/main",
            "refs/heads/--output=ran",
            "refs/remotes/origin/--output=ran",
        ] {
            sandbox.git(&repo, &["update-ref", name, &head]);
        }
        assert_changed(&changed(&sandbox, &repo), "origin/main", &["new.md"]);

        // A default branch whose name looks like an option.
        let head = "refs/remotes/origin/HEAD";
        let odd = "refs/remotes/origin/--output=ran";
        sandbox.git(&repo, &["symbolic-ref", head, odd]);
        assert_changed(&changed(&sandbox, &repo), "origin/--output=ran", &[]);
        assert!(!repo.join("ran").exists());
    }

    #[test]
    fn without_a_default_branch_commits_are_said_to_be_missing() {
        let sandbox = Sandbox::new();
        let repo = repo_on(&sandbox, "repo", "feature");
        commit_file(&sandbox, &repo, "committed.md");
        write(&repo, "untracked.md", "new");
        let changes = changed(&sandbox, &repo);
        assert_eq!(changes.compared_with, "the last commit");
        assert_eq!(changes.paths, ["untracked.md"]);
        let commits = "Changes in the commits of this branch are not included.";
        let none = "there is no main, master or trunk.";
        assert_gaps(&changes, &["No default branch was found", none, commits]);
    }

    /// The advice given when none is found must work, whatever the remote is called.
    #[test]
    fn a_clone_of_one_branch_can_be_given_the_default_branch() {
        for remote in ["origin", "company"] {
            let sandbox = Sandbox::new();
            clone_of(&sandbox, "development");
            let origin = sandbox.path("origin");
            sandbox.git(&origin, &["checkout", "--quiet", "-b", "topic"]);
            commit_file(&sandbox, &origin, "new.md");
            sandbox.git(&origin, &["checkout", "--quiet", "development"]);
            let clone = ["clone", "--quiet", "--single-branch", "--branch=topic"];
            let from = ["--origin", remote, "../origin", "../one"];
            sandbox.git(&origin, &[&clone[..], &from[..]].concat());
            let repo = sandbox.path("one");
            let changes = changed(&sandbox, &repo);
            assert_gaps(&changes, &["No default branch was found"]);
            let advice = advice(&changes, "development");
            assert_eq!(advice.len(), 3, "{changes:?}");
            follow(&sandbox, &repo, &advice);
            let expected = format!("{remote}/development");
            assert_changed(&changed(&sandbox, &repo), &expected, &["new.md"]);
        }
    }

    /// People paste the advice into a shell.
    #[test]
    fn no_command_is_advised_without_a_remote_that_has_a_plain_name() {
        let sandbox = Sandbox::new();
        let repo = repo_on(&sandbox, "repo", "feature");
        commit_file(&sandbox, &repo, "committed.md");
        // Some people set this for every repository, and it is not a remote.
        sandbox.git(&repo, &["config", "remote.origin.prune", "true"]);
        for odd in ["", "$(touch ran)", "a;b", "--all"] {
            let changes = changed(&sandbox, &repo);
            assert_gaps(&changes, &["No default branch was found"]);
            assert!(advice(&changes, "main").is_empty(), "{changes:?}");
            sandbox.git(
                &repo,
                &["config", &format!("remote.{odd}.url"), "../origin"],
            );
        }
        let changes = changed(&sandbox, &repo);
        assert!(advice(&changes, "main").is_empty(), "{changes:?}");
    }
}

#[test]
fn without_commits_every_file_counts() {
    let sandbox = Sandbox::new();
    let repo = clone_of(&sandbox, "main");
    // This branch has no commits, although the repository does. Without care,
    // Git would take the tag instead.
    sandbox.git(&repo, &["update-ref", "refs/tags/HEAD", "HEAD"]);
    sandbox.git(&repo, &["checkout", "--quiet", "--orphan", "new"]);
    write(&repo, "untracked.md", "new");
    fs::remove_file(repo.join("other.md")).unwrap();
    let expected = ["base.md", "other.md", "untracked.md"];
    let nothing = "nothing, because Git found no commit on this branch";
    assert_changed(&changed(&sandbox, &repo), nothing, &expected);
}

#[test]
fn a_shallow_clone_without_the_shared_commit_says_so() {
    let sandbox = Sandbox::new();
    clone_of(&sandbox, "main");
    let origin = sandbox.path("origin");
    sandbox.git(&origin, &["checkout", "--quiet", "-b", "topic"]);
    commit_file(&sandbox, &origin, "new.md");
    sandbox.git(&origin, &["checkout", "--quiet", "main"]);
    commit_file(&sandbox, &origin, "only-on-main.md");
    // Git ignores the depth of a local clone unless told not to.
    let clone = ["clone", "--quiet", "--no-local", "--depth=1"];
    let from = [
        "--no-single-branch",
        "--branch=topic",
        "../origin",
        "../shallow",
    ];
    sandbox.git(&origin, &[&clone[..], &from[..]].concat());
    let repo = sandbox.path("shallow");
    write(&repo, "untracked.md", "new");

    let changes = changed(&sandbox, &repo);
    let latest = "the latest commit of origin/main in this clone";
    assert_eq!(changes.compared_with, latest);
    // More than changed on this branch, but nothing less.
    let expected = ["new.md", "only-on-main.md", "untracked.md"];
    assert_eq!(changes.paths, expected);
    let gaps = [
        "only on origin/main may be listed too",
        "git fetch --unshallow",
    ];
    assert_gaps(&changes, &gaps);

    sandbox.git(&repo, &["fetch", "--quiet", "--unshallow"]);
    let expected = ["new.md", "untracked.md"];
    assert_changed(
        &changed(&sandbox, &repo),
        "shared with origin/main",
        &expected,
    );
}

/// With its default branch alone, a shallow clone lacks nothing that matters.
#[test]
fn a_branch_made_in_a_shallow_clone_is_compared_exactly() {
    let sandbox = Sandbox::new();
    clone_of(&sandbox, "main");
    let origin = sandbox.path("origin");
    let clone = ["clone", "--quiet", "--no-local", "--depth=1"];
    sandbox.git(
        &origin,
        &[&clone[..], &["../origin", "../shallow"]].concat(),
    );
    let repo = sandbox.path("shallow");
    sandbox.git(&repo, &["checkout", "--quiet", "-b", "topic"]);
    commit_file(&sandbox, &repo, "new.md");
    assert_changed(&changed(&sandbox, &repo), "origin/main", &["new.md"]);
}

#[test]
fn a_branch_that_shares_no_commit_is_compared_with_the_latest() {
    let sandbox = Sandbox::new();
    let repo = clone_of(&sandbox, "main");
    sandbox.git(&repo, &["checkout", "--quiet", "--orphan", "pages"]);
    fs::remove_file(repo.join("other.md")).unwrap();
    commit_file(&sandbox, &repo, "new.md");
    let changes = changed(&sandbox, &repo);
    assert_eq!(changes.paths, ["new.md", "other.md"]);
    assert_gaps(&changes, &["they share no commit"]);
}

#[test]
fn a_linked_worktree_has_its_own_changes() {
    let sandbox = Sandbox::new();
    let repo = clone_of(&sandbox, "main");
    commit_file(&sandbox, &repo, "in-main-worktree.md");
    let add = ["worktree", "add", "--quiet", "-b", "linked", "../linked"];
    sandbox.git(&repo, &[&add[..], &["origin/main"]].concat());
    let linked = sandbox.path("linked");
    commit_file(&sandbox, &linked, "new.md");
    write(&linked, "untracked.md", "new");
    let expected = ["new.md", "untracked.md"];
    assert_changed(&changed(&sandbox, &linked), "origin/main", &expected);
}

#[test]
fn file_names_may_have_spaces_and_non_english_characters() {
    let sandbox = Sandbox::new();
    let repo = clone_of(&sandbox, "main");
    let names = ["-n.md", "a b.md", "日本語/Zoë.md"];
    for (index, name) in names.iter().enumerate() {
        write(&repo, name, "new");
        if index == 0 {
            sandbox.commit(&repo);
        } else if index == 1 {
            sandbox.git(&repo, &["add", "."]);
        }
    }
    write(&repo, "日本語/Zoë.md", "new");
    assert_changed(&changed(&sandbox, &repo), "origin/main", &names);
}

/// Windows does not allow these names.
#[cfg(unix)]
#[test]
fn file_names_cannot_break_the_output() {
    let sandbox = Sandbox::new();
    let repo = clone_of(&sandbox, "main");
    for name in ["a\nb.md", "c\x1b[31m\".md", ":(top)d.md"] {
        write(&repo, name, "new");
        sandbox.commit(&repo);
        write(&repo, name, "changed since");
    }
    let expected = [":(top)d.md", "a\nb.md", "c\x1b[31m\".md"];
    assert_changed(&changed(&sandbox, &repo), "origin/main", &expected);
}

/// Git does not look at these files, so it cannot say whether they changed.
#[test]
fn files_that_git_was_told_not_to_compare_are_named() {
    let sandbox = Sandbox::new();
    let repo = clone_of(&sandbox, "main");
    for name in ["assumed", "assumed-gone", "skipped", "skipped-gone"] {
        write(&repo, format!("{name}.md"), "text");
    }
    sandbox.commit(&repo);
    sandbox.git(
        &repo,
        &["push", "--quiet", "origin", "feature:refs/heads/topic"],
    );
    sandbox.git(&repo, &["branch", "--force", "main", "HEAD"]);
    sandbox.git(&repo, &["remote", "remove", "origin"]);
    for (option, name) in [
        ("--assume-unchanged", "assumed"),
        ("--skip-worktree", "skipped"),
    ] {
        let (kept, gone) = (format!("{name}.md"), format!("{name}-gone.md"));
        sandbox.git(&repo, &["update-index", option, &kept, &gone]);
        write(&repo, kept, "changed since");
        fs::remove_file(repo.join(gone)).unwrap();
    }
    let changes = changed(&sandbox, &repo);
    assert_eq!(changes.paths, ["assumed-gone.md", "skipped-gone.md"]);
    assert_gaps(&changes, &["2 files", "assumed.md, skipped.md"]);

    // This is how a sparse checkout marks a file that it leaves out.
    sandbox.git(&repo, &["config", "core.sparseCheckout", "true"]);
    let changes = changed(&sandbox, &repo);
    let left_out = "skipped-gone.md".to_owned();
    assert!(!changes.paths.contains(&left_out), "{changes:?}");
}

const FLAGS: [&str; 2] = ["--assume-unchanged", "--skip-worktree"];

/// Git applies only one of the options that undo this in each command.
#[test]
fn the_advice_for_files_that_git_does_not_compare_works() {
    for flags in [&FLAGS[..1], &FLAGS[1..], &FLAGS] {
        let sandbox = Sandbox::new();
        let repo = clone_of(&sandbox, "main");
        for flag in flags {
            sandbox.git(&repo, &["update-index", flag, "base.md"]);
        }
        write(&repo, "base.md", "changed since");
        let changes = changed(&sandbox, &repo);
        assert!(changes.paths.is_empty(), "{changes:?}");
        assert_gaps(&changes, &["1 file, ", "base.md"]);
        let advice = advice(&changes, "base.md");
        assert_eq!(advice.len(), flags.len(), "{changes:?}");
        follow(&sandbox, &repo, &advice);
        assert_changed(&changed(&sandbox, &repo), "origin/main", &["base.md"]);
    }
}

/// Git explains at length that a folder outside a sparse checkout is there.
#[test]
fn a_sparse_checkout_is_not_a_gap() {
    let sandbox = Sandbox::new();
    let repo = clone_of(&sandbox, "main");
    for path in ["left-out/a.md", "kept/a.md"] {
        commit_file(&sandbox, &repo, path);
    }
    sandbox.git(&repo, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    let set = ["sparse-checkout", "set", "--cone", "--sparse-index", "kept"];
    sandbox.git(&repo, &set);
    assert!(!repo.join("left-out").exists());
    assert_changed(&changed(&sandbox, &repo), "origin/main", &[]);

    write(&repo, "left-out/new.md", "new");
    write(&repo, "AGENTS.md", "text");
    let expected = ["AGENTS.md", "left-out/new.md"];
    assert_changed(&changed(&sandbox, &repo), "origin/main", &expected);
    let check = check(&sandbox, &repo);
    assert_eq!(check.code, Some(0), "{check:?}");
    assert_eq!(check.stdout.lines().count(), 1, "{check:?}");
}

#[test]
fn a_damaged_index_is_an_error() {
    let sandbox = Sandbox::new();
    let repo = clone_of(&sandbox, "main");
    fs::write(repo.join(".git/index"), "not an index").unwrap();
    let run = run(&mut sandbox.loadline(&repo, &["context", "--changed"]));
    assert_failure(&run, &["Git could not open", "fatal:"]);
}

/// This setting stops only the commands that compare.
#[test]
fn it_is_an_error_if_git_can_compare_nothing() {
    let sandbox = Sandbox::new();
    let repo = clone_of(&sandbox, "main");
    sandbox.git(&repo, &["config", "diff.renameLimit", "wrong"]);
    let run = run(&mut sandbox.loadline(&repo, &["context", "--changed"]));
    assert_failure(&run, &["diff.renamelimit"]);
}

/// Without the folders of the last commit, only the files on disk can be compared.
#[test]
fn a_missing_object_in_the_last_commit_leaves_the_files_on_disk() {
    let sandbox = Sandbox::new();
    let repo = repo_on(&sandbox, "repo", "main");
    commit_file(&sandbox, &repo, "base.md");
    commit_file(&sandbox, &repo, "staged.md");
    sandbox.git(&repo, &["branch", "feature"]);
    let tree = sandbox.git(&repo, &["rev-parse", "HEAD^{tree}"]);
    let object = repo.join(".git/objects").join(&tree[..2]).join(&tree[2..]);
    // Git makes objects read-only, and Windows then refuses to remove them.
    fs::rename(object, sandbox.path("object")).unwrap();
    write(&repo, "base.md", "changed since");
    let changes = changed(&sandbox, &repo);
    assert_eq!(changes.compared_with, "what is staged");
    assert_eq!(changes.paths, ["base.md"]);
    let missing = "Changes that are committed or staged are not included.";
    assert_gaps(
        &changes,
        &["Git could not compare with the last commit", missing],
    );

    // The same if this branch has no commits of its own. Git is asked only once.
    sandbox.git(&repo, &["symbolic-ref", "HEAD", "refs/heads/feature"]);
    let changes = changed(&sandbox, &repo);
    assert_eq!(changes.compared_with, "what is staged");
    assert_gaps(&changes, &["the last commit shared with main: ", missing]);
    assert_eq!(changes.gaps.len(), 2, "{changes:?}");
}

/// What was wrong with the first choice no longer matters.
#[test]
fn only_the_commit_that_was_compared_has_its_gaps_given() {
    let sandbox = Sandbox::new();
    let repo = clone_of(&sandbox, "main");
    let tree = sandbox.git(&repo, &["rev-parse", "HEAD^{tree}"]);
    sandbox.git(&repo, &["checkout", "--quiet", "--orphan", "pages"]);
    commit_file(&sandbox, &repo, "new.md");
    let object = repo.join(".git/objects").join(&tree[..2]).join(&tree[2..]);
    fs::rename(object, sandbox.path("object")).unwrap();
    let changes = changed(&sandbox, &repo);
    assert_eq!(changes.compared_with, "the last commit");
    let commits = "Changes in the commits of this branch are not included.";
    assert_gaps(&changes, &["Git could not compare with", commits]);
    assert_eq!(changes.gaps.len(), 2, "{changes:?}");
}

/// Git goes on after this error, and reports success.
#[cfg(unix)]
#[test]
fn a_file_that_git_cannot_examine_is_named() {
    let sandbox = Sandbox::new();
    let repo = clone_of(&sandbox, "main");
    write(&repo, "docs/a.md", "text");
    sandbox.commit(&repo);
    sandbox.git(&repo, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    fs::remove_dir_all(repo.join("docs")).unwrap();
    // A link to itself.
    std::os::unix::fs::symlink("docs", repo.join("docs")).unwrap();
    write(&repo, "base.md", "changed since");
    let changes = changed(&sandbox, &repo);
    assert_eq!(changes.paths, ["base.md", "docs"]);
    assert_gaps(&changes, &["While comparing, Git said: docs/a.md"]);
}

/// What is said while the submodule at `module` is on disk.
const NOT_IN_MODULE: &str = "What belongs to another Git repository, such as a submodule, is not \
                             included: module.";

/// Adds a submodule at `module`, and commits it to main and to `origin/main`.
fn with_submodule(sandbox: &Sandbox) -> (PathBuf, PathBuf) {
    let library = repo_on(sandbox, "library", "main");
    commit_file(sandbox, &library, "inside.md");
    let repo = clone_of(sandbox, "main");
    // By default, Git does not clone submodules from a local path.
    let allow = ["-c", "protocol.file.allow=always"];
    let add = ["submodule", "--quiet", "add", "../library", "module"];
    sandbox.git(&repo, &["remote", "set-url", "origin", "../origin"]);
    sandbox.git(&repo, &[&allow[..], &add[..]].concat());
    sandbox.commit(&repo);
    let head = sandbox.git(&repo, &["rev-parse", "HEAD"]);
    sandbox.git(&repo, &["update-ref", "refs/remotes/origin/main", &head]);
    let module = repo.join("module");
    (repo, module)
}

/// E-014. What changes inside a submodule belongs to it, but which commit it is
/// at belongs to this repository.
#[test]
fn a_submodule_at_another_commit_is_listed_as_one_path() {
    let sandbox = Sandbox::new();
    let (repo, module) = with_submodule(&sandbox);
    write(&module, "untracked.md", "new");
    write(&module, "inside.md", "changed since");
    let assert_module = |paths: &[&str]| {
        let changes = changed(&sandbox, &repo);
        assert_changed_except(&changes, "origin/main", paths, &[NOT_IN_MODULE]);
    };
    assert_module(&[]);

    commit_file(&sandbox, &module, "new.md");
    assert_module(&["module"]);
    // Git would leave it out with this setting.
    sandbox.git(&repo, &["config", "submodule.module.ignore", "all"]);
    assert_module(&["module"]);
    sandbox.git(&repo, &["add", "--force", "module"]);
    assert_module(&["module"]);
}

/// Git says nothing about changes in them, so Loadline must.
#[test]
fn other_repositories_on_disk_are_named_in_one_sentence() {
    let sandbox = Sandbox::new();
    let (repo, module) = with_submodule(&sandbox);
    sandbox.git(&repo, &["init", "--quiet", "nested"]);
    write(&repo, "nested/new.md", "new");
    let both = NOT_IN_MODULE.replace("module.", "module, nested.");
    let changes = changed(&sandbox, &repo);
    assert_changed_except(&changes, "origin/main", &[], &[&both]);
    let args = ["context", "--changed", "module", "nested", "."];
    let changes = changed_by(&mut sandbox.loadline(&repo, &args));
    assert_changed_except(&changes, "origin/main", &[], &[&both]);

    // Until it is checked out, a submodule is an empty folder, or no folder.
    fs::remove_dir_all(repo.join("nested")).unwrap();
    fs::rename(&module, sandbox.path("moved")).unwrap();
    fs::create_dir(&module).unwrap();
    assert_changed(&changed(&sandbox, &repo), "origin/main", &[]);
}

/// A submodule is a folder, like nothing else that Git tracks.
#[test]
fn a_submodule_that_git_was_told_not_to_compare_is_named() {
    for flag in FLAGS {
        let sandbox = Sandbox::new();
        let (repo, module) = with_submodule(&sandbox);
        commit_file(&sandbox, &module, "new.md");
        sandbox.git(&repo, &["update-index", flag, "module"]);
        let changes = changed(&sandbox, &repo);
        assert!(changes.paths.is_empty(), "{flag}: {changes:?}");
        assert_gaps(&changes, &["1 file, ", ": module. Undo"]);
        follow(&sandbox, &repo, &advice(&changes, "module"));
        let changes = changed(&sandbox, &repo);
        assert_changed_except(&changes, "origin/main", &["module"], &[NOT_IN_MODULE]);

        // Without its folder, it is a change like any other.
        sandbox.git(&repo, &["update-index", flag, "module"]);
        fs::rename(&module, sandbox.path("moved")).unwrap();
        assert_changed(&changed(&sandbox, &repo), "origin/main", &["module"]);
    }
}

/// Long ago, but not zero, because Git trusts every date if the index has that.
const OLD: Duration = Duration::from_secs(1_000_000_000);

/// Dates a file, for tests that cannot wait for time to pass.
fn set_time(path: &Path, since_1970: Duration) {
    let file = File::options().write(true).open(path).unwrap();
    file.set_modified(SystemTime::UNIX_EPOCH + since_1970)
        .unwrap();
}

/// Makes every file at least as new as the index, as some are straight after
/// `git add`. Then Git cannot trust their dates, and compares their contents.
fn make_index_old(repo: &Path) {
    set_time(&repo.join(".git/index"), OLD);
}

/// E-083. A filter is a shell command, which Git runs even on Windows, where it
/// brings its own shell. In each test, plain Git runs it first, to show that the
/// repository really is a trap.
mod programs_named_in_the_config {
    use super::*;

    /// Runs plain Git, which may fail, and asserts that this ran a program.
    #[track_caller]
    fn assert_trap(sandbox: &Sandbox, git: &mut Command) {
        git.output().unwrap();
        assert!(sandbox.path("ran").exists(), "Git ran nothing: {git:?}");
        fs::remove_file(sandbox.path("ran")).unwrap();
    }

    fn diff_files(sandbox: &Sandbox, repo: &Path) -> Command {
        let mut git = sandbox.command("git", repo);
        git.args(["diff-files", "--name-only"]);
        git
    }

    #[track_caller]
    fn assert_nothing_ran(sandbox: &Sandbox, changes: &Changes) {
        assert!(!sandbox.path("ran").exists(), "{changes:?}");
    }

    const CLEAN: &str = "touch ../ran; cat";

    /// A clone in which this filter applies to `filtered.md`, which was added a
    /// moment ago.
    fn clone_with_attribute(sandbox: &Sandbox, filter: &str) -> PathBuf {
        let repo = clone_of(sandbox, "main");
        write(
            &repo,
            ".gitattributes",
            format!("filtered.md filter={filter}\n"),
        );
        write(&repo, "filtered.md", "text\n");
        sandbox.git(&repo, &["add", "."]);
        make_index_old(&repo);
        repo
    }

    const ADDED: [&str; 2] = [".gitattributes", "filtered.md"];

    #[test]
    fn no_filter_is_run_whatever_its_name() {
        // The first also has the only filter that stays open for several files. Git
        // stops when one does not answer, so no other could show that it ran.
        let names = [
            "a=b",
            "plain",
            "a.b",
            "a=b.clean",
            "",
            "MiXed",
            "Zoë",
            "-c",
            "#\\",
        ];
        for (key, required, names) in [
            ("process", "true", &names[..1]),
            ("clean", "true", &names),
            ("clean", "false", &names),
        ] {
            let sandbox = Sandbox::new();
            let repo = clone_of(&sandbox, "main");
            let (mut attributes, mut config) = (String::new(), String::new());
            for (index, name) in names.iter().enumerate() {
                attributes += &format!("{index}.md filter={name}\n");
                let name = name.replace('\\', r"\\");
                config += &format!(
                    "[filter \"{name}\"]\n{key} = \"touch ../ran-{index}; cat\"\n\
                     required = {required}\n"
                );
                write(&repo, format!("{index}.md"), "text\n");
            }
            write(&repo, ".gitattributes", attributes);
            sandbox.git(&repo, &["add", "."]);
            append(&repo.join(".git/config"), &config);
            make_index_old(&repo);

            diff_files(&sandbox, &repo).output().unwrap();
            for index in 0..names.len() {
                // This fails if Git did not run the filter.
                fs::remove_file(sandbox.path(format!("ran-{index}"))).unwrap();
            }
            let changes = changed(&sandbox, &repo);
            for (index, name) in names.iter().enumerate() {
                let ran = sandbox.path(format!("ran-{index}"));
                assert!(!ran.exists(), "{key} of {name:?}: {changes:?}");
            }
            assert_eq!(changes.paths.len(), names.len() + 1, "{changes:?}");
            assert!(changes.gaps.is_empty(), "{changes:?}");
        }
    }

    fn append(path: &Path, text: &str) {
        let old = fs::read_to_string(path).unwrap_or_default();
        fs::write(path, format!("{old}\n{text}")).unwrap();
    }

    #[test]
    fn no_filter_is_run_wherever_it_is_set() {
        let config = format!("[FILTER \"a=b\"]\nCLEAN = \"{CLEAN}\"\n");
        for place in ["included", "worktree", "home"] {
            let sandbox = Sandbox::new();
            let repo = clone_with_attribute(&sandbox, "a=b");
            match place {
                "included" => {
                    append(&repo.join(".git/more"), &config);
                    let include = "[includeIf \"onbranch:feature\"]\npath = more\n";
                    append(&repo.join(".git/config"), include);
                }
                "worktree" => {
                    sandbox.git(&repo, &["config", "extensions.worktreeConfig", "true"]);
                    append(&repo.join(".git/config.worktree"), &config);
                }
                _ => append(&sandbox.path("home/gitconfig"), &config),
            }
            assert_trap(&sandbox, &mut diff_files(&sandbox, &repo));
            let changes = changed(&sandbox, &repo);
            assert_nothing_ran(&sandbox, &changes);
            assert_changed(&changes, "origin/main", &ADDED);
        }
    }

    /// Settings in the environment beat those in files, so they must not beat the
    /// protection. They must still work otherwise.
    #[test]
    fn no_filter_is_run_if_the_environment_has_settings() {
        let parameters = format!("'filter.a=b.clean'='{CLEAN}'");
        let counted = [
            ("GIT_CONFIG_COUNT", "2"),
            ("GIT_CONFIG_KEY_0", "filter.a=b.clean"),
            ("GIT_CONFIG_VALUE_0", CLEAN),
            ("GIT_CONFIG_KEY_1", "core.excludesFile"),
            ("GIT_CONFIG_VALUE_1", "../home/ignore"),
        ];
        let passed_on = [("GIT_CONFIG_PARAMETERS", parameters.as_str())];
        // This changes what `git config` reads, but not what other commands do.
        let diverted = [("GIT_CONFIG", "../home/ignore")];
        for variables in [&counted[..], &passed_on, &diverted] {
            let sandbox = Sandbox::new();
            let repo = clone_with_attribute(&sandbox, "a=b");
            write(&sandbox.path("home"), "ignore", "");
            write(&repo, "a.private", "new");
            if variables == counted {
                write(&sandbox.path("home"), "ignore", "*.private\n");
            } else {
                fs::remove_file(repo.join("a.private")).unwrap();
            }
            if variables == diverted {
                sandbox.git(&repo, &["config", "filter.a=b.clean", CLEAN]);
            }
            let variables = variables.iter().copied();
            assert_trap(
                &sandbox,
                diff_files(&sandbox, &repo).envs(variables.clone()),
            );
            let mut command = sandbox.loadline(&repo, &["context", "--changed"]);
            let changes = changed_by(command.envs(variables));
            assert_nothing_ran(&sandbox, &changes);
            assert_changed(&changes, "origin/main", &ADDED);
        }
    }

    /// Git compares contents to find where a file came from.
    #[test]
    fn nothing_is_run_for_a_renamed_file() {
        let sandbox = Sandbox::new();
        let repo = clone_of(&sandbox, "main");
        write(&repo, ".gitattributes", "* filter=evil\n");
        sandbox.git(&repo, &["config", "diff.renames", "copies"]);
        sandbox.git(&repo, &["mv", "base.md", "renamed.md"]);
        sandbox.git(&repo, &["add", "."]);
        fs::rename(repo.join("other.md"), repo.join("moved.md")).unwrap();
        sandbox.git(&repo, &["add", "--intent-to-add", "moved.md"]);
        sandbox.git(&repo, &["config", "filter.evil.clean", CLEAN]);
        assert_trap(
            &sandbox,
            diff_files(&sandbox, &repo).args(["--find-renames=10%"]),
        );
        let changes = changed(&sandbox, &repo);
        assert_nothing_ran(&sandbox, &changes);
        let expected = [
            ".gitattributes",
            "base.md",
            "moved.md",
            "other.md",
            "renamed.md",
        ];
        assert_changed(&changes, "origin/main", &expected);
    }

    #[test]
    fn nothing_is_run_in_a_submodule() {
        for has_moved in [false, true] {
            let sandbox = Sandbox::new();
            let (repo, module) = with_submodule(&sandbox);
            if has_moved {
                commit_file(&sandbox, &module, "new.md");
                sandbox.git(&repo, &["add", "module"]);
            }
            let ran = sandbox.path("ran").display().to_string();
            let ran = ran.replace('\\', "/");
            let filter = format!("touch '{ran}'; cat");
            sandbox.git(&module, &["config", "filter.evil.clean", &filter]);
            let monitor = format!("touch '{ran}' #");
            sandbox.git(&module, &["config", "core.fsmonitor", &monitor]);
            write(&module, ".gitattributes", "* filter=evil\n");
            // Only a submodule at the commit in the index is looked into.
            let index = sandbox.git(&module, &["rev-parse", "--git-path", "index"]);
            set_time(&module.join(index), OLD);
            assert_trap(&sandbox, &mut diff_files(&sandbox, &repo));

            let changes = changed(&sandbox, &repo);
            assert_nothing_ran(&sandbox, &changes);
            let expected: &[&str] = if has_moved { &["module"] } else { &[] };
            assert_changed_except(&changes, "origin/main", expected, &[NOT_IN_MODULE]);
        }
    }

    #[test]
    fn no_other_program_is_run() {
        let sandbox = Sandbox::new();
        let repo = clone_with_attribute(&sandbox, "none");
        append(&repo.join(".gitattributes"), "* diff=evil\n");
        commit_file(&sandbox, &repo, "new.md");
        write(&repo, "new.md", "changed since\n");
        let touch = "touch ../ran #";
        for name in [
            "core.fsmonitor",
            "core.pager",
            "core.sshCommand",
            "diff.evil.command",
            "diff.evil.textconv",
            "diff.external",
            "pager.config",
            "pager.diff-files",
            "pager.diff-index",
            "pager.for-each-ref",
            // Since Git 2.54, a hook may be set here too.
            "hook.evil.command",
        ] {
            sandbox.git(&repo, &["config", name, touch]);
        }
        for event in ["post-index-change", "reference-transaction"] {
            sandbox.git(&repo, &["config", "--add", "hook.evil.event", event]);
        }
        make_index_old(&repo);
        let _ = fs::remove_file(sandbox.path("ran"));
        for arguments in [&["diff-files", "--name-only"][..], &["diff-files", "-p"]] {
            assert_trap(&sandbox, sandbox.command("git", &repo).args(arguments));
        }
        let changes = changed(&sandbox, &repo);
        assert_nothing_ran(&sandbox, &changes);
        let expected = [".gitattributes", "filtered.md", "new.md"];
        assert_changed(&changes, "origin/main", &expected);
    }

    /// A partial clone may lack the folders of old commits, and Git would fetch
    /// them with a program that the config names.
    #[test]
    fn missing_objects_are_not_fetched_but_said_to_be_missing() {
        let sandbox = Sandbox::new();
        clone_of(&sandbox, "main");
        let origin = sandbox.path("origin");
        sandbox.git(&origin, &["config", "uploadpack.allowFilter", "true"]);
        sandbox.git(&origin, &["checkout", "--quiet", "-b", "topic"]);
        commit_file(&sandbox, &origin, "new.md");
        sandbox.git(&origin, &["checkout", "--quiet", "main"]);
        let clone = ["clone", "--quiet", "--no-local", "--filter=tree:0"];
        let from = ["--branch=topic", "../origin", "../partial"];
        sandbox.git(&origin, &[&clone[..], &from[..]].concat());
        let repo = sandbox.path("partial");
        write(&repo, "untracked.md", "new");
        let fetch = "touch ../ran; false";
        sandbox.git(&repo, &["config", "remote.origin.uploadpack", fetch]);
        let compare = ["diff-index", "--cached", "refs/remotes/origin/main"];
        assert_trap(&sandbox, sandbox.command("git", &repo).args(compare));

        let changes = changed(&sandbox, &repo);
        assert_nothing_ran(&sandbox, &changes);
        assert_eq!(changes.compared_with, "the last commit");
        assert_eq!(changes.paths, ["untracked.md"]);
        let commits = "Changes in the commits of this branch are not included.";
        assert_gaps(&changes, &["Git could not compare with", commits]);
    }
}

/// Git takes a few hundredths of a second here, so this fails only if something
/// has become much slower.
#[test]
#[ignore = "a benchmark, which writes 5,000 files and needs a computer that is not busy"]
fn a_thousand_changes_in_five_thousand_files_are_found_quickly() {
    let sandbox = Sandbox::new();
    let origin = repo_on(&sandbox, "origin", "main");
    let path = |number: usize| format!("package{}/{number}.rs", number % 50);
    for number in 0..5_000 {
        write(&origin, path(number), "text\n".repeat(number % 200));
    }
    sandbox.commit(&origin);
    sandbox.git(&origin, &["clone", "--quiet", "../origin", "../repo"]);
    let repo = sandbox.path("repo");
    sandbox.git(&repo, &["checkout", "--quiet", "-b", "feature"]);
    for number in 0..1_000 {
        write(&repo, path(number), "changed\n");
        if number == 499 {
            sandbox.commit(&repo);
        }
    }
    for is_racy in [false, true] {
        if is_racy {
            make_index_old(&repo);
        }
        let mut times = [Duration::ZERO; 6].map(|_| {
            let started = std::time::Instant::now();
            let changes = changed(&sandbox, &repo);
            assert_eq!(changes.paths.len(), 1_000);
            started.elapsed()
        });
        times.sort_unstable();
        eprintln!("took {:?} to {:?}", times[0], times[5]);
        assert!(times[2] < Duration::from_secs(1), "{times:?}");
    }
}
