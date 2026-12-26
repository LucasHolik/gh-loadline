//! Runs `loadline init --hook`, and then real commits. Git for Windows runs hooks with the
//! shell that it brings, so these are the same on every platform.

mod common;

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use common::{Run, Sandbox, assert_failure, run, write};

const HOOK: &str = ".git/hooks/pre-commit";
const CREATED: &str = "\n- .git/hooks/pre-commit: created. ";
const NOTICE: &str = "Loadline is not installed, so this commit was not checked.";
const STOPPED: &str = "`loadline check` failed on the files on disk";
/// A line that is over every limit of tokens.
const TOO_LONG: usize = 20_000;

/// What a hook finds on the PATH.
#[derive(Clone, Copy, Debug)]
enum Installed {
    Loadline,
    /// Only `gh`, with Loadline as an extension. It is a stand-in.
    Extension,
    Nothing,
}

/// The PATH of whoever runs the tests, without any Loadline. Cargo adds the folder of the
/// built one on Windows.
fn path_with(sandbox: &Sandbox, installed: Installed) -> OsString {
    let binary = Path::new(env!("CARGO_BIN_EXE_loadline"));
    let has_loadline = |own: &PathBuf| own.join(binary.file_name().unwrap()).exists();
    let path = std::env::var_os("PATH").unwrap();
    let mut folders: Vec<_> = std::env::split_paths(&path)
        .filter(|own| !has_loadline(own))
        .collect();
    match installed {
        Installed::Loadline => folders.insert(0, binary.parent().unwrap().to_owned()),
        Installed::Extension => {
            let folder = sandbox.path("only-gh");
            let binary = binary.to_str().unwrap().replace('\\', "/");
            let gh = format!(
                "#!/bin/sh\n[ \"$1\" = loadline ] || exit 1\nshift\nexec '{binary}' \"$@\"\n"
            );
            write(&folder, "gh", gh);
            allow_running(&folder.join("gh"));
            folders.insert(0, folder);
        }
        Installed::Nothing => {}
    }
    std::env::join_paths(folders).unwrap()
}

/// Git, ready to commit with this installed.
fn git_with(sandbox: &Sandbox, folder: &Path, installed: Installed) -> Command {
    let mut command = sandbox.command("git", folder);
    command
        .env("PATH", path_with(sandbox, installed))
        // Where a real gh would look for its extensions.
        .env("XDG_DATA_HOME", sandbox.path("home"));
    for own in ["user.name=Test", "user.email=test@example.com"] {
        command.args(["-c", own]);
    }
    command
}

fn commit_with(sandbox: &Sandbox, folder: &Path, installed: Installed, args: &[&str]) -> Run {
    let mut command = git_with(sandbox, folder, installed);
    let all = ["commit", "--quiet", "--message=Test"];
    run(command.args(all).args(args))
}

fn commit(sandbox: &Sandbox, folder: &Path, args: &[&str]) -> Run {
    commit_with(sandbox, folder, Installed::Loadline, args)
}

#[track_caller]
fn assert_through(run: &Run) {
    assert_eq!(run.code, Some(0), "{run:?}");
    assert!(!run.stderr.contains(STOPPED), "{run:?}");
    assert!(!run.stderr.contains(NOTICE), "{run:?}");
}

#[track_caller]
fn assert_stopped(run: &Run) {
    assert_eq!(run.code, Some(1), "{run:?}");
    assert!(run.stderr.contains(STOPPED), "{run:?}");
}

fn allow_running(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    #[cfg(not(unix))]
    let _ = path;
}

/// Every file, folder and link here. Of what is in `.git`, it has only the config and the
/// hooks, because recent versions of Git tidy up the rest in the background.
fn snapshot(repo: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut folders = vec![repo.to_owned()];
    while let Some(folder) = folders.pop() {
        let is_git = folder.ends_with(".git");
        for entry in fs::read_dir(folder).unwrap() {
            let entry = entry.unwrap();
            let name = entry.file_name();
            if is_git && name != "hooks" && name != "config" {
                continue;
            }
            let kind = entry.file_type().unwrap();
            let contents = if kind.is_symlink() {
                let target = fs::read_link(entry.path()).unwrap();
                target.to_string_lossy().as_bytes().to_vec()
            } else if kind.is_dir() {
                folders.push(entry.path());
                Vec::new()
            } else {
                fs::read(entry.path()).unwrap()
            };
            found.insert(entry.path(), contents);
        }
    }
    found
}

fn init_hook(sandbox: &Sandbox, folder: &Path, args: &[&str]) -> Run {
    run(&mut sandbox.loadline(folder, &[&["init", "--hook"], args].concat()))
}

/// Names only what differs, because all of it is long.
#[track_caller]
fn assert_same(now: &BTreeMap<PathBuf, Vec<u8>>, before: &BTreeMap<PathBuf, Vec<u8>>) {
    let paths = now.keys().chain(before.keys());
    let changed: Vec<_> = paths
        .filter(|&own| now.get(own) != before.get(own))
        .collect();
    assert!(changed.is_empty(), "{changed:?}");
}

/// Runs it, first with `--dry-run`, which must say the same and change nothing.
#[track_caller]
fn set_up(sandbox: &Sandbox, folder: &Path) -> String {
    let before = snapshot(&sandbox.path(""));
    let dry = init_hook(sandbox, folder, &["--dry-run"]);
    assert_eq!((dry.code, dry.stderr.as_str()), (Some(0), ""), "{dry:?}");
    assert_same(&snapshot(&sandbox.path("")), &before);
    let run = init_hook(sandbox, folder, &[]);
    assert_eq!((run.code, run.stderr.as_str()), (Some(0), ""), "{run:?}");
    let is_changed = snapshot(&sandbox.path("")) != before;
    let start = "Nothing was written, because of --dry-run. This is what `loadline init --hook` \
                 would say:\n\n";
    let start = if is_changed { start } else { "" };
    assert_eq!(dry.stdout, start.to_owned() + &run.stdout);
    run.stdout
}

/// A repository that is set up and has one commit, but no hook yet.
fn repo(sandbox: &Sandbox) -> PathBuf {
    let repo = sandbox.repo("repo");
    let init = run(&mut sandbox.loadline(&repo, &["init"]));
    assert_eq!(init.code, Some(0), "{init:?}");
    write(&repo, "src/a.rs", "first\n");
    sandbox.commit(&repo);
    repo
}

/// The same with the hook.
#[track_caller]
fn repo_with_hook(sandbox: &Sandbox) -> PathBuf {
    let repo = repo(sandbox);
    let text = set_up(sandbox, &repo);
    assert_has(&text, &[CREATED]);
    repo
}

/// Runs it where nothing may be installed, and returns what it says.
#[track_caller]
fn assert_not_installed(sandbox: &Sandbox, repo: &Path, expected: &[&str]) -> String {
    let before = snapshot(&sandbox.path(""));
    let text = set_up(sandbox, repo);
    assert_same(&snapshot(&sandbox.path("")), &before);
    assert_has(&text, expected);
    assert_lacks(&text, &["pre-commit: created"]);
    text
}

#[track_caller]
fn assert_has(text: &str, expected: &[&str]) {
    for own in expected {
        assert!(text.contains(own), "{own:?} is not in {text}");
    }
}

#[track_caller]
fn assert_lacks(text: &str, unexpected: &[&str]) {
    for own in unexpected {
        assert!(!text.contains(own), "{own:?} is in {text}");
    }
}

/// The first lines after this text that are to be used as they are, without their indent.
#[track_caller]
fn lines_after(text: &str, start: &str) -> String {
    let (_, rest) = text.split_once(start).expect(start);
    let is_line = |own: &&str| own.starts_with("     ") || own.is_empty();
    let lines = rest.lines().skip(1).take_while(is_line);
    let lines: Vec<_> = lines.map(|own| own.get(5..).unwrap_or_default()).collect();
    lines
        .join("\n")
        .trim_end()
        .trim_start_matches('\n')
        .to_owned()
        + "\n"
}

fn stage(sandbox: &Sandbox, repo: &Path, path: &str, contents: &str) {
    write(repo, path, contents);
    sandbox.git(repo, &["add", path]);
}

fn too_long() -> String {
    "word ".repeat(TOO_LONG)
}

/// The hook lets a commit through where nobody has Loadline, so the tests of that would fail
/// where somebody has it in one of the folders that the hook adds.
fn is_installed_for_everybody() -> bool {
    let folders = ["/opt/homebrew/bin/loadline", "/usr/local/bin/loadline"];
    let found = folders.iter().any(|own| Path::new(own).exists());
    if found {
        eprintln!("skipped in part, because Loadline is installed for everybody here");
    }
    found
}

/// A commit goes through exactly when `check` passes, or Loadline is not installed.
#[test]
fn a_commit_goes_through_exactly_when_the_check_passes() {
    let sandbox = Sandbox::new();
    let repo = repo_with_hook(&sandbox);
    let agents = fs::read_to_string(repo.join("AGENTS.md")).unwrap();
    let config = fs::read_to_string(repo.join("loadline.toml")).unwrap();
    for installed in [Installed::Loadline, Installed::Extension] {
        stage(&sandbox, &repo, "src/a.rs", &format!("{installed:?}\n"));
        assert_through(&commit_with(&sandbox, &repo, installed, &[]));

        stage(&sandbox, &repo, "AGENTS.md", &too_long());
        let stopped = commit_with(&sandbox, &repo, installed, &[]);
        assert_stopped(&stopped);
        assert_has(&stopped.stderr, &["error: AGENTS.md is "]);
        stage(&sandbox, &repo, "AGENTS.md", &agents);

        // This gives exit code 2.
        stage(&sandbox, &repo, "loadline.toml", "version = 9\n");
        let stopped = commit_with(&sandbox, &repo, installed, &[]);
        assert_stopped(&stopped);
        assert_has(&stopped.stderr, &["error: loadline.toml"]);
        stage(&sandbox, &repo, "loadline.toml", &config);
    }
    if is_installed_for_everybody() {
        return;
    }
    stage(&sandbox, &repo, "AGENTS.md", &too_long());
    let through = commit_with(&sandbox, &repo, Installed::Nothing, &[]);
    assert_eq!(through.code, Some(0), "{through:?}");
    let link = "https://github.com/LucasHolik/gh-loadline";
    assert_has(&through.stderr, &[NOTICE, link]);
    assert_lacks(&through.stderr, &[STOPPED]);
}

/// Apps with a window often have a short PATH.
#[test]
fn the_folder_of_cargo_is_looked_at_too() {
    let sandbox = Sandbox::new();
    let repo = repo_with_hook(&sandbox);
    let binary = Path::new(env!("CARGO_BIN_EXE_loadline"));
    let folder = sandbox.path("home/.cargo/bin");
    fs::create_dir_all(&folder).unwrap();
    fs::copy(binary, folder.join(binary.file_name().unwrap())).unwrap();
    stage(&sandbox, &repo, "AGENTS.md", &too_long());
    assert_stopped(&commit_with(&sandbox, &repo, Installed::Nothing, &[]));
}

/// E-019. What is staged does not matter, and the message says so.
#[test]
fn the_files_on_disk_count_and_not_what_is_staged() {
    let sandbox = Sandbox::new();
    let repo = repo_with_hook(&sandbox);
    let agents = fs::read_to_string(repo.join("AGENTS.md")).unwrap();
    stage(&sandbox, &repo, "src/a.rs", "new\n");
    write(&repo, "AGENTS.md", too_long());
    let stopped = commit(&sandbox, &repo, &[]);
    assert_stopped(&stopped);
    assert_has(&stopped.stderr, &["It does not look at what is staged."]);
    stage(&sandbox, &repo, "AGENTS.md", &too_long());
    write(&repo, "AGENTS.md", agents);
    assert_through(&commit(&sandbox, &repo, &[]));
}

/// Git runs the hook at the top, and gives it another index for the last two.
#[test]
fn every_way_to_commit_is_checked() {
    let sandbox = Sandbox::new();
    let repo = repo_with_hook(&sandbox);
    let agents = fs::read_to_string(repo.join("AGENTS.md")).unwrap();
    let src = repo.join("src");
    for (number, args) in [&["--all"][..], &["a.rs"], &["--include", "a.rs"]]
        .into_iter()
        .enumerate()
    {
        write(&repo, "src/a.rs", format!("{number}\n"));
        write(&repo, "AGENTS.md", too_long());
        assert_stopped(&commit(&sandbox, &src, args));
        write(&repo, "AGENTS.md", &agents);
        assert_through(&commit(&sandbox, &src, args));
        assert_eq!(sandbox.git(&repo, &["status", "--short"]), "");
    }
}

#[test]
fn a_linked_worktree_shares_the_hook_and_is_checked_itself() {
    let sandbox = Sandbox::new();
    let repo = repo(&sandbox);
    sandbox.git(&repo, &["worktree", "add", "--quiet", "../linked"]);
    let linked = sandbox.path("linked");
    let text = set_up(&sandbox, &linked);
    let line = text
        .lines()
        .find(|own| own.contains(": created. "))
        .unwrap();
    let path = line.strip_prefix("- ").unwrap();
    let path = path.split_once(": created. ").unwrap().0;
    assert!(path.ends_with("/repo/.git/hooks/pre-commit"), "{text}");
    assert!(Path::new(path).is_absolute(), "{text}");
    assert!(repo.join(HOOK).is_file());
    let text = set_up(&sandbox, &repo);
    assert_has(
        &text,
        &["\n- .git/hooks/pre-commit: the hook of Loadline, "],
    );

    write(&linked, "AGENTS.md", too_long());
    stage(&sandbox, &repo, "src/a.rs", "main\n");
    assert_through(&commit(&sandbox, &repo, &[]));
    stage(&sandbox, &linked, "src/a.rs", "linked\n");
    assert_stopped(&commit(&sandbox, &linked.join("src"), &[]));
    sandbox.git(&linked, &["checkout", "--quiet", "AGENTS.md"]);
    assert_through(&commit(&sandbox, &linked.join("src"), &[]));
}

/// E-035. Git then gives the hook `GIT_WORK_TREE=.`, or only `GIT_DIR`, and in the last case
/// there is no `.git` at the top.
#[test]
fn a_working_tree_given_to_git_is_the_one_that_is_checked() {
    let sandbox = Sandbox::new();
    let repo = repo_with_hook(&sandbox);
    let git_dir = format!("--git-dir={}", repo.join(".git").to_str().unwrap());
    let other = sandbox.path("other");
    for file in ["AGENTS.md", "CLAUDE.md", "loadline.toml", "src/a.rs"] {
        write(&other, file, fs::read(repo.join(file)).unwrap());
    }
    write(
        &other,
        "loadline-baseline.toml",
        fs::read(repo.join("loadline-baseline.toml")).unwrap(),
    );
    let work_tree = format!("--work-tree={}", other.to_str().unwrap());
    let cases = [
        (&repo, repo.join("src"), vec!["--work-tree=.."]),
        (&other, sandbox.path("home"), vec![&git_dir, &work_tree]),
        (&other, other.clone(), vec![&git_dir]),
    ];
    for (number, (top, folder, options)) in cases.into_iter().enumerate() {
        let commit = || {
            let mut git = git_with(&sandbox, &folder, Installed::Loadline);
            git.args(&options);
            run(git.args(["commit", "--quiet", "--all", "--message=Test"]))
        };
        let agents = fs::read(top.join("AGENTS.md")).unwrap();
        write(top, "src/a.rs", format!("{number}\n"));
        write(top, "AGENTS.md", too_long());
        assert_stopped(&commit());
        write(top, "AGENTS.md", agents);
        assert_through(&commit());
    }
}

#[test]
fn a_submodule_and_a_separate_git_folder_have_their_own() {
    let sandbox = Sandbox::new();
    let origin = sandbox.repo("origin");
    write(&origin, "a.rs", "");
    sandbox.commit(&origin);
    let repo = sandbox.repo("repo");
    let allow = ["-c", "protocol.file.allow=always"];
    let add = ["submodule", "--quiet", "add", "../origin", "sub"];
    sandbox.git(&repo, &[&allow[..], &add[..]].concat());
    let separate = sandbox.path("separate");
    fs::create_dir(&separate).unwrap();
    let args = ["init", "--quiet", "--separate-git-dir=../elsewhere"];
    sandbox.git(&separate, &args);
    for (top, folder) in [
        (repo.join("sub"), repo.join(".git/modules/sub")),
        (separate, sandbox.path("elsewhere")),
    ] {
        assert_has(&set_up(&sandbox, &top), &["hooks/pre-commit: created. "]);
        assert!(folder.join("hooks/pre-commit").is_file());
        sandbox.git(&top, &["add", "."]);
        let agents = fs::read(top.join("AGENTS.md")).unwrap();
        write(&top, "AGENTS.md", too_long());
        assert_stopped(&commit(&sandbox, &top, &[]));
        write(&top, "AGENTS.md", agents);
        assert_through(&commit(&sandbox, &top, &[]));
    }
    assert!(!repo.join(HOOK).exists());
}

#[test]
fn a_second_run_changes_nothing_and_says_so() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    // Both at once, from a subfolder.
    write(&repo, "src/a.rs", "");
    let text = set_up(&sandbox, &repo.join("src"));
    let expected = [
        "\n- AGENTS.md: created, ",
        CREATED,
        "on the files on disk, not on what is staged",
        "Other clones do not get it, so run `loadline check` in CI too\n",
        "and commit AGENTS.md, CLAUDE.md, loadline-baseline.toml and loadline.toml.\n",
    ];
    assert_has(&text, &expected);
    let expected = "Loadline is set up here already, and there was nothing to write.\n\
                    - .git/hooks/pre-commit: the hook of Loadline, installed already\n";
    assert_eq!(set_up(&sandbox, &repo), expected);
    // Without the option, nobody is told about hooks.
    fs::remove_file(repo.join(HOOK)).unwrap();
    let plain = run(&mut sandbox.loadline(&repo, &["init"]));
    assert_lacks(&plain.stdout, &["hook"]);
    assert!(!repo.join(HOOK).exists());
}

#[cfg(unix)]
#[test]
fn whoever_may_read_the_hook_may_run_it() {
    use std::os::unix::fs::PermissionsExt;
    let sandbox = Sandbox::new();
    let repo = repo_with_hook(&sandbox);
    let mode = |path: &str| fs::metadata(repo.join(path)).unwrap().permissions().mode() & 0o777;
    // As the umask has it.
    let usual = mode("loadline.toml");
    assert_eq!(mode(HOOK), usual | (usual & 0o444) >> 2);
}

#[test]
fn a_hook_of_loadline_that_somebody_changed_stays() {
    let sandbox = Sandbox::new();
    let repo = repo_with_hook(&sandbox);
    let hook = fs::read_to_string(repo.join(HOOK)).unwrap();
    // It must have no carriage return, or the shell of Git for Windows cannot run it.
    assert!(hook.starts_with("#!/bin/sh\n") && !hook.contains('\r'));
    write(&repo, HOOK, hook.clone() + "# mine\n");
    let expected = [
        "somebody has edited it",
        "delete it and run `loadline init --hook` again.",
    ];
    assert_not_installed(&sandbox, &repo, &expected);
    fs::remove_file(repo.join(HOOK)).unwrap();
    assert_has(&set_up(&sandbox, &repo), &[CREATED]);
    assert_eq!(fs::read_to_string(repo.join(HOOK)).unwrap(), hook);
}

/// Following what it prints gives a hook that does the same.
#[test]
fn a_hook_of_somebody_else_stays_and_can_run_the_check_too() {
    let sandbox = Sandbox::new();
    let repo = repo(&sandbox);
    write(&repo, HOOK, "#!/bin/sh\necho theirs >&2\n");
    allow_running(&repo.join(HOOK));
    let expected = [
        "There is a pre-commit hook already, .git/hooks/pre-commit, so none was installed.",
        "above any line that ends the script",
    ];
    let text = assert_not_installed(&sandbox, &repo, &expected);
    assert_lacks(&text, &["chmod"]);
    let lines = lines_after(&text, "add this to it, ");
    write(
        &repo,
        HOOK,
        format!("#!/bin/sh\necho theirs >&2\n{lines}exit 0\n"),
    );
    assert_printed_lines_work(&sandbox, &repo);
    let expected = "nothing to write.\n- .git/hooks/pre-commit: runs `loadline check` already, so \
                    it stays as it is\n";
    assert_not_installed(&sandbox, &repo, &[expected]);
}

/// Checks a script with the printed lines through real commits.
#[track_caller]
fn assert_printed_lines_work(sandbox: &Sandbox, repo: &Path) {
    let agents = fs::read(repo.join("AGENTS.md")).unwrap();
    for installed in [Installed::Loadline, Installed::Extension] {
        let commit = || {
            let args = ["--all", "--allow-empty"];
            commit_with(sandbox, repo, installed, &args)
        };
        write(repo, "AGENTS.md", too_long());
        let stopped = commit();
        assert_eq!(stopped.code, Some(1), "{stopped:?}");
        assert_has(&stopped.stderr, &["error: AGENTS.md is "]);
        write(repo, "AGENTS.md", &agents);
        assert_through(&commit());
    }
    if is_installed_for_everybody() {
        return;
    }
    write(repo, "AGENTS.md", too_long());
    let through = commit_with(sandbox, repo, Installed::Nothing, &["--all"]);
    assert_eq!(through.code, Some(0), "{through:?}");
    write(repo, "AGENTS.md", &agents);
}

#[test]
fn whatever_is_at_the_name_of_the_hook_stays() {
    let sandbox = Sandbox::new();
    let repo = repo(&sandbox);
    // Git runs this one on Windows, and it is no text.
    write(&repo, ".git/hooks/pre-commit.exe", [0, 159, 146, 150]);
    let expected = [
        "There is a pre-commit hook already, .git/hooks/pre-commit.exe, ",
        "have it run `loadline check`",
    ];
    assert_not_installed(&sandbox, &repo, &expected);
    fs::remove_file(repo.join(".git/hooks/pre-commit.exe")).unwrap();
    fs::create_dir(repo.join(HOOK)).unwrap();
    let expected = ["There is something at .git/hooks/pre-commit already that Git cannot run"];
    assert_not_installed(&sandbox, &repo, &expected);
    fs::remove_dir(repo.join(HOOK)).unwrap();
    write(&repo, ".git/hooks/pre-commit.sample", "#!/bin/sh\n");
    assert_has(&set_up(&sandbox, &repo), &[CREATED]);
}

// Creating symlinks on Windows needs a privilege that a user may not have, and it has no
// permission to run a file.
#[cfg(unix)]
#[test]
fn links_and_hooks_that_git_ignores_stay_too() {
    use std::os::unix::fs::symlink;
    let sandbox = Sandbox::new();
    let repo = repo(&sandbox);
    let hook = repo.join(HOOK);
    let cannot_run = ["already that Git cannot run", "Move it away"];
    symlink("gone", &hook).unwrap();
    assert_not_installed(&sandbox, &repo, &cannot_run);

    for (text, expected) in [
        ("#!/bin/sh\n", "add this to it, "),
        ("#!/bin/sh\nloadline check\n", "loadline check` already"),
    ] {
        fs::remove_file(&hook).unwrap();
        write(&repo, "scripts/hook", text);
        allow_running(&repo.join("scripts/hook"));
        symlink("../../scripts/hook", &hook).unwrap();
        assert_not_installed(&sandbox, &repo, &[expected]);
    }
    // Nothing is read outside the repository, so nothing is said about what is in it.
    fs::remove_file(&hook).unwrap();
    write(&sandbox.path(""), "outside", "#!/bin/sh\nloadline check\n");
    allow_running(&sandbox.path("outside"));
    symlink("../../../outside", &hook).unwrap();
    assert_not_installed(&sandbox, &repo, &["add this to it, "]);

    let not_run = "is not executable, so Git ignores it. Make it executable with `chmod +x`";
    fs::remove_file(&hook).unwrap();
    for (text, expected) in [
        ("#!/bin/sh\n", "It is not executable"),
        ("loadline check\n", "runs `loadline check`, but is not"),
    ] {
        fs::write(&hook, text).unwrap();
        assert_not_installed(&sandbox, &repo, &[not_run, expected]);
    }
    // Our own is no use like this either.
    fs::remove_file(&hook).unwrap();
    set_up(&sandbox, &repo);
    let text = fs::read(&hook).unwrap();
    fs::remove_file(&hook).unwrap();
    fs::write(&hook, text).unwrap();
    let expected = ["the hook of Loadline, is not executable", not_run];
    assert_not_installed(&sandbox, &repo, &expected);
    allow_running(&hook);
    assert_not_installed(
        &sandbox,
        &repo,
        &["the hook of Loadline, installed already"],
    );
}

#[test]
fn a_missing_folder_of_hooks_is_created() {
    let sandbox = Sandbox::new();
    let repo = repo(&sandbox);
    fs::remove_dir_all(repo.join(".git/hooks")).unwrap();
    assert_has(&set_up(&sandbox, &repo), &[CREATED]);
    write(&repo, "AGENTS.md", too_long());
    assert_stopped(&commit(&sandbox, &repo, &["--all"]));
}

/// Then what is said must be true about both halves.
#[test]
fn the_setup_stays_if_the_hook_cannot_be_installed() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    fs::remove_dir_all(repo.join(".git/hooks")).unwrap();
    write(&repo, ".git/hooks", "a file");
    let before = snapshot(&repo);
    let reason = "the pre-commit hook could not be installed. Git looks for hooks in .git/hooks, \
                  but that is not a folder. Move it away, then try again.\n\n";
    let dry = init_hook(&sandbox, &repo, &["--dry-run"]);
    let expected = [
        reason,
        "Nothing was written, because of --dry-run. This is what `loadline init` would say:\n\n",
        "\n- AGENTS.md: created, ",
    ];
    assert_failure(&dry, &expected);
    assert_same(&snapshot(&repo), &before);
    let failed = init_hook(&sandbox, &repo, &[]);
    let expected = [
        reason,
        "Everything else is done. This is what `loadline init` says:\n\n",
        "\n- AGENTS.md: created, ",
    ];
    assert_failure(&failed, &expected);
    for run in [&dry, &failed] {
        assert_lacks(&run.stderr, &["pre-commit: created"]);
    }
    let check = common::check(&sandbox, &repo);
    assert_eq!(check.code, Some(0), "{check:?}");
    // Following it completes the rest.
    fs::remove_file(repo.join(".git/hooks")).unwrap();
    assert_has(&set_up(&sandbox, &repo), &[CREATED]);
}

#[cfg(unix)]
#[test]
fn a_folder_that_is_read_only_leaves_nothing_behind() {
    use std::os::unix::fs::PermissionsExt;
    let sandbox = Sandbox::new();
    let repo = repo(&sandbox);
    let set_mode = |path: &str, mode| {
        fs::set_permissions(repo.join(path), fs::Permissions::from_mode(mode)).unwrap();
    };
    set_mode(".git/hooks", 0o555);
    if fs::write(repo.join(".git/hooks/probe"), "").is_ok() {
        eprintln!("skipped, because permissions do not stop root from writing");
        return;
    }
    let before = snapshot(&repo);
    let run = init_hook(&sandbox, &repo, &[]);
    let expected = [
        ".git/hooks/pre-commit could not be created: ",
        "you may write there, then try again.",
        "Everything else is done.",
    ];
    assert_failure(&run, &expected);
    assert_same(&snapshot(&repo), &before);
    set_mode(".git/hooks", 0o755);
}

#[test]
fn no_hook_is_installed_if_the_setup_fails() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("repo");
    write(&repo, "AGENTS.md", [b'a', 0xff]);
    let before = snapshot(&repo);
    let run = init_hook(&sandbox, &repo, &[]);
    assert_failure(
        &run,
        &["AGENTS.md is not valid UTF-8", "Nothing was changed."],
    );
    assert_lacks(&run.stderr, &["hook"]);
    assert_same(&snapshot(&repo), &before);
}

/// The folder is somebody else's, or shared by many repositories.
#[test]
fn nothing_is_written_where_the_folder_of_hooks_was_chosen() {
    let sandbox = Sandbox::new();
    let repo = repo(&sandbox);
    let shared = sandbox.path("shared hooks");
    let whole = shared.to_str().unwrap().replace('\\', "/");
    let default = repo.join(".git/hooks");
    let default = default.to_str().unwrap();
    for (scope, value, shown) in [
        ("--local", ".githooks", ".githooks/pre-commit"),
        ("--global", whole.as_str(), "/shared hooks/pre-commit"),
        ("--global", "~/hooks", "/home/hooks/pre-commit"),
        ("--local", "../beside", "/beside/pre-commit"),
        ("--local", default, ".git/hooks/pre-commit"),
    ] {
        sandbox.git(&repo, &["config", scope, "core.hooksPath", value]);
        let text = assert_not_installed(
            &sandbox,
            &repo,
            &["because core.hooksPath is set to `", "`chmod +x`", shown],
        );
        // It is the same from below, and for a folder that is there.
        let below = init_hook(&sandbox, &repo.join("src"), &[]);
        let start = "from the top of the repository";
        assert_has(&below.stdout, &[shown, start]);
        assert_has(&text, &["     #!/bin/sh\n"]);
        assert_lacks(&(text + &below.stdout), &["/../", "?"]);
        sandbox.git(&repo, &["config", scope, "--unset", "core.hooksPath"]);
    }

    sandbox.git(&repo, &["config", "core.hooksPath", ".githooks"]);
    let text = set_up(&sandbox, &repo);
    let lines = lines_after(&text, "Create .githooks/pre-commit");
    write(&repo, ".githooks/pre-commit", "#!/bin/sh\nexit 0\n");
    allow_running(&repo.join(".githooks/pre-commit"));
    let add = "Add this to .githooks/pre-commit, above any line that ends the script";
    let expected = [add, "every repository that uses this folder"];
    assert_not_installed(&sandbox, &repo, &expected);
    write(&repo, ".githooks/pre-commit", lines);
    assert_printed_lines_work(&sandbox, &repo);
    let expected = ["- .githooks/pre-commit: runs `loadline check` already, so no other hook"];
    assert_not_installed(&sandbox, &repo, &expected);
}

/// People do this to switch hooks off.
#[test]
fn a_chosen_folder_that_is_none_is_explained() {
    let sandbox = Sandbox::new();
    let repo = repo(&sandbox);
    write(&repo, "file", "");
    for (value, shown) in [("", "an empty value"), ("file", "`file`")] {
        sandbox.git(&repo, &["config", "core.hooksPath", value]);
        let set = format!("core.hooksPath is set to {shown} in the config of Git. That is no");
        let expected = [&set, "`git config --show-origin core.hooksPath`"];
        assert_not_installed(&sandbox, &repo, &expected);
    }
    sandbox.git(&repo, &["config", "--unset", "core.hooksPath"]);
    assert_has(&set_up(&sandbox, &repo), &[CREATED]);
}

/// Also on the command line of Git, for an alias.
#[test]
fn a_setting_for_one_command_counts_and_is_safe_to_print() {
    let sandbox = Sandbox::new();
    let repo = repo(&sandbox);
    let mut command = sandbox.loadline(&repo, &["init", "--hook"]);
    command
        .env("GIT_CONFIG_COUNT", "1")
        .env("GIT_CONFIG_KEY_0", "core.hooksPath")
        .env("GIT_CONFIG_VALUE_0", "a\u{1b}[31m\nb");
    let run = run(&mut command);
    assert_eq!(run.code, Some(0), "{run:?}");
    assert_has(&run.stdout, &[r"core.hooksPath is set to `a\u{1b}[31m\nb`"]);
    assert_lacks(&run.stdout, &["\u{1b}"]);
    assert!(!repo.join(HOOK).exists());
}

/// A folder of hooks that is a link belongs to somebody else too.
#[cfg(unix)]
#[test]
fn nothing_is_written_through_a_link() {
    let sandbox = Sandbox::new();
    let repo = repo(&sandbox);
    fs::remove_dir_all(repo.join(".git/hooks")).unwrap();
    std::os::unix::fs::symlink("../../shared", repo.join(".git/hooks")).unwrap();
    // It leads nowhere at first.
    for expected in [
        ".git/hooks is a symlink. That is no folder, so Git runs no hooks here, and none was \
         installed. If you want one, remove that link, and run",
        "that may not be its own, because .git/hooks is a symlink, so no hook was installed. \
         Create ",
    ] {
        let text = assert_not_installed(&sandbox, &repo, &[expected]);
        assert_lacks(&text, &["core.hooksPath"]);
        fs::create_dir_all(sandbox.path("shared")).unwrap();
    }
}

/// Each manager with a file that shows it, where the lines go, and what they are.
#[test]
fn a_hook_manager_gets_lines_to_add_and_no_hook() {
    let json = "\"pre-commit\": \"loadline check\"\n";
    let shell = "if loadline --version >/dev/null 2>&1; then loadline check || exit 1\n";
    let yaml = "  - repo: local\n    hooks:\n      - id: loadline\n";
    let cases = [
        (
            ".husky/commit-msg",
            "",
            "Husky",
            "Create .husky/pre-commit with this",
            shell,
        ),
        (
            ".husky/pre-commit",
            "npm test\n",
            "Husky",
            "Add this to .husky/pre-commit, above",
            shell,
        ),
        (
            "package.json",
            r#"{"devDependencies": {"husky": "^9"}}"#,
            "Husky",
            "Create .husky/pre-commit with this",
            shell,
        ),
        (
            "package.json",
            r#"{"devDependencies": {"husky": "^4"}, "husky": {"hooks": {}}}"#,
            "Husky",
            "Add this below `husky.hooks` in package.json, or",
            json,
        ),
        (
            ".huskyrc.json",
            "{}",
            "Husky",
            "Add this below `hooks` in .huskyrc.json, or",
            json,
        ),
        (
            ".vite-hooks/pre-commit",
            "vp staged\n",
            "Vite+",
            "Add this to .vite-hooks/pre-commit, above",
            shell,
        ),
        (
            ".pre-commit-config.yaml",
            "repos: []\n",
            "pre-commit",
            "Add this below `repos:` in .pre-commit-config.yaml, with",
            yaml,
        ),
        (
            "prek.toml",
            "",
            "prek",
            "Add this at the end of prek.toml:",
            "[[repos]]\nrepo = \"local\"\n\n[[repos.hooks]]\n",
        ),
        (
            "lefthook.yml",
            "",
            "Lefthook",
            "Add this to lefthook.yml, below",
            "pre-commit:\n  jobs:\n",
        ),
        (
            ".config/lefthook.toml",
            "",
            "Lefthook",
            "Add this to .config/lefthook.toml:",
            "[[pre-commit.jobs]]\n",
        ),
        (
            ".lefthook-local.jsonc",
            "{}",
            "Lefthook",
            "Add this to .lefthook-local.jsonc, below",
            "\"pre-commit\": { \"jobs\": [\n",
        ),
        (
            "package.json",
            r#"{"simple-git-hooks": {}}"#,
            "simple-git-hooks",
            "Add this below `simple-git-hooks` in package.json, or",
            json,
        ),
        (
            ".simple-git-hooks.json",
            "{}",
            "simple-git-hooks",
            "Add this to .simple-git-hooks.json, or",
            json,
        ),
        (
            "package.json",
            r#"{"gitHooks": {}}"#,
            "yorkie",
            "Add this below `gitHooks` in package.json, or",
            json,
        ),
        (
            "hk.pkl",
            "",
            "hk",
            "Add this in hk.pkl to the `steps`",
            "[\"loadline\"] { check = \"loadline check\" }\n",
        ),
        (
            ".overcommit.yml",
            "",
            "Overcommit",
            "Add this to .overcommit.yml, below",
            "PreCommit:\n  Loadline:\n",
        ),
    ];
    let sandbox = Sandbox::new();
    for (number, (file, contents, name, how, lines)) in cases.into_iter().enumerate() {
        let repo = sandbox.repo(format!("repo-{number}"));
        write(&repo, file, contents);
        let text = set_up(&sandbox, &repo);
        let start = format!("\n1. This repository uses {name}, so no hook was installed. {how}");
        assert_has(&text, &[&start]);
        assert!(!repo.join(HOOK).exists());
        let printed = lines_after(&text, how);
        assert!(printed.starts_with(lines), "{printed}");
        // Once they are there, it knows.
        let (_, target) = how.split_once(" this ").unwrap_or(("", how));
        let target = target
            .split([' ', ',', ':'])
            .find(|own| own.contains('.') && !own.starts_with('`'))
            .unwrap_or(".husky/pre-commit");
        let old = fs::read_to_string(repo.join(target)).unwrap_or_default();
        write(&repo, target, old + &printed);
        let expected = format!("\n- {target}: runs `loadline check` already, so no other hook");
        let run = init_hook(&sandbox, &repo, &[]);
        assert_has(&run.stdout, &[&expected]);
        assert!(!repo.join(HOOK).exists());
    }
}

/// These are not the files of a manager, but look a little like them.
#[test]
fn other_files_do_not_keep_the_hook_away() {
    let sandbox = Sandbox::new();
    let repo = repo(&sandbox);
    let package = r#"{"scripts": {"prepare": "husky"}, "keywords": ["simple-git-hooks"]}"#;
    write(&repo, "package.json", package);
    write(&repo, "examples/.husky/pre-commit", "");
    write(&repo, "docs/lefthook.yml", "");
    write(&repo, "lefthook.md", "");
    assert_has(&set_up(&sandbox, &repo), &[CREATED]);
}

/// Husky 9 sets it to a folder of its own, and runs the scripts in the folder above with
/// `sh -e`.
#[test]
fn husky_in_use_runs_the_printed_lines() {
    let sandbox = Sandbox::new();
    let repo = repo(&sandbox);
    write(
        &repo,
        "package.json",
        r#"{"devDependencies": {"husky": "^9"}}"#,
    );
    let own = "web/.husky/_";
    write(
        &repo,
        format!("{own}/pre-commit"),
        "#!/bin/sh\nsh -e web/.husky/pre-commit \"$@\"\n",
    );
    allow_running(&repo.join(format!("{own}/pre-commit")));
    sandbox.git(&repo, &["config", "core.hooksPath", own]);
    let create = "This repository uses Husky, so no hook was installed. Create \
                  web/.husky/pre-commit with this";
    let text = assert_not_installed(&sandbox, &repo, &[create]);
    assert_lacks(&text, &["core.hooksPath"]);
    let lines = lines_after(&text, create);
    write(&repo, "web/.husky/pre-commit", lines);
    sandbox.git(&repo, &["add", "."]);
    assert_printed_lines_work(&sandbox, &repo);
}

#[test]
fn several_managers_are_all_named() {
    let sandbox = Sandbox::new();
    let repo = repo_with_hook(&sandbox);
    write(&repo, ".pre-commit-config.yaml", "repos: []\n");
    write(&repo, "lefthook.yml", "");
    let expected = [
        "This repository uses pre-commit and Lefthook, so no hook was installed. Do one of these",
        "\n   Add this below `repos:` in .pre-commit-config.yaml",
        "\n   Add this to lefthook.yml",
        "Then delete .git/hooks/pre-commit, which `loadline init --hook` installed before.",
    ];
    assert_not_installed(&sandbox, &repo, &expected);
    // One is enough.
    write(&repo, "lefthook.yml", "run: loadline check\n");
    let expected = ["- lefthook.yml: runs `loadline check` already"];
    assert_not_installed(&sandbox, &repo, &expected);
}

/// Git sets variables for its hooks that would lead elsewhere.
#[test]
fn it_can_run_inside_a_hook() {
    let sandbox = Sandbox::new();
    let repo = repo(&sandbox);
    sandbox.git(&repo, &["worktree", "add", "--quiet", "../linked"]);
    let hook = ".git/hooks/post-commit";
    let script = "#!/bin/sh\ncd src || exit\nloadline init --hook >../../out 2>&1\n";
    write(&repo, hook, script);
    allow_running(&repo.join(hook));
    for folder in [repo.clone(), sandbox.path("linked")] {
        let run = commit(&sandbox, &folder, &["--allow-empty"]);
        assert_eq!(run.code, Some(0), "{run:?}");
        let out = fs::read_to_string(sandbox.path("out")).unwrap();
        assert_has(&out, &["/hooks/pre-commit: created. "]);
        fs::remove_file(repo.join(HOOK)).unwrap();
    }
}
