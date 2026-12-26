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
const RUNS: &str = "runs `loadline check` already, so no other hook was installed\n";
/// A line that is over every limit of tokens.
const TOO_LONG: usize = 20_000;

/// How a stand-in for `gh` lists its extensions, as the real one does if nobody watches.
/// Without a token it refuses, like the real one where nobody has signed in.
const LIST: &str = "if [ \"$1 $2\" = 'extension list' ]; then\n\
                    [ -n \"$GH_TOKEN\" ] || exit 4\n\
                    printf 'gh loadline\\towner/gh-loadline\\tv1.0.0\\n'; exit 0; fi\n";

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
                "#!/bin/sh\n{LIST}[ \"$1\" = loadline ] || exit 1\nshift\nexec '{binary}' \"$@\"\n"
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
        .env_remove("GH_TOKEN")
        .env_remove("GITHUB_TOKEN")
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

/// Commits where only this script has the name of a program, `loadline` or `gh`.
fn commit_with_script(sandbox: &Sandbox, repo: &Path, name: &str, script: &str) -> Run {
    let folder = sandbox.path(format!("only-this-{name}"));
    write(&folder, name, format!("#!/bin/sh\n{script}"));
    allow_running(&folder.join(name));
    let path = path_with(sandbox, Installed::Nothing);
    let folders = std::iter::once(folder).chain(std::env::split_paths(&path));
    let mut git = git_with(sandbox, repo, Installed::Nothing);
    git.env("PATH", std::env::join_paths(folders).unwrap());
    run(git.args(["commit", "--allow-empty", "--message=Test"]))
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
    let is_for_everybody = is_installed_for_everybody();
    for installed in [Installed::Loadline, Installed::Extension] {
        // The hook would find that one before the extension.
        if is_for_everybody && matches!(installed, Installed::Extension) {
            continue;
        }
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
    if is_for_everybody {
        return;
    }
    stage(&sandbox, &repo, "AGENTS.md", &too_long());
    let through = commit_with(&sandbox, &repo, Installed::Nothing, &[]);
    assert_eq!(through.code, Some(0), "{through:?}");
    let link = "https://github.com/LucasHolik/gh-loadline";
    assert_has(&through.stderr, &[NOTICE, link]);
    assert_lacks(&through.stderr, &[STOPPED]);
}

/// Then nobody knows whether the check would pass, and the message must not blame the files.
#[test]
fn a_loadline_that_cannot_run_stops_the_commit_and_says_so() {
    let sandbox = Sandbox::new();
    let repo = repo_with_hook(&sandbox);
    for (code, is_the_check) in [
        (127, false),
        (139, false),
        (101, false),
        (1, true),
        (2, true),
    ] {
        let run = commit_with_script(&sandbox, &repo, "loadline", &format!("exit {code}\n"));
        assert_eq!(run.code, Some(1), "{run:?}");
        let failed = format!("because Loadline itself failed, with exit code {code}.");
        assert_eq!(run.stderr.contains(STOPPED), is_the_check, "{run:?}");
        assert_eq!(run.stderr.contains(&failed), !is_the_check, "{run:?}");
    }
}

/// The same for the extension of gh, which must not count as missing then.
#[test]
fn an_extension_that_cannot_run_stops_the_commit_too() {
    let sandbox = Sandbox::new();
    let repo = repo_with_hook(&sandbox);
    if is_installed_for_everybody() {
        return;
    }
    // The real gh gives 255 for one that crashes, and 1 for one that cannot start.
    for code in [1, 101, 127, 255] {
        let script = format!("{LIST}exit {code}\n");
        let stopped = commit_with_script(&sandbox, &repo, "gh", &script);
        assert_eq!(stopped.code, Some(1), "{code}: {stopped:?}");
        assert_has(&stopped.stderr, &["The commit was stopped, because "]);
        assert_lacks(&stopped.stderr, &[NOTICE]);
    }
    assert_through(&commit_with_script(&sandbox, &repo, "gh", LIST));
    // No extension at all, and one with a name that only starts the same.
    let other = LIST.replace("loadline", "loadline-of-others");
    for list in ["", &other] {
        let script = format!("{list}exit 1\n");
        let through = commit_with_script(&sandbox, &repo, "gh", &script);
        assert_eq!(through.code, Some(0), "{through:?}");
        assert_has(&through.stderr, &[NOTICE]);
    }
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
        "created. `git commit` now runs `loadline check` first in this clone, on the files on disk, \
         not on what is staged, and stops if that fails.",
        "Git does not run it for a rebase, or for a merge, cherry-pick or revert without conflicts, \
         and other clones do not get it, so run `loadline check` in CI too\n",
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
    let expected = format!("nothing to write.\n- .git/hooks/pre-commit: {RUNS}");
    assert_not_installed(&sandbox, &repo, &[&expected]);
}

/// Whatever is wrong with it, nothing may go unchecked in silence.
#[test]
fn the_printed_lines_tell_a_loadline_that_fails_from_none() {
    let sandbox = Sandbox::new();
    let repo = repo(&sandbox);
    write(&repo, HOOK, "#!/bin/sh\n");
    allow_running(&repo.join(HOOK));
    let lines = lines_after(&set_up(&sandbox, &repo), "add this to it, ");
    write(&repo, HOOK, format!("#!/bin/sh\n{lines}"));
    for code in [1, 101, 127, 139] {
        // The real gh gives 1 for an extension that cannot start, as for one it does not have.
        for (name, start) in [("loadline", ""), ("gh", LIST)] {
            let script = format!("{start}exit {code}\n");
            let stopped = commit_with_script(&sandbox, &repo, name, &script);
            assert_eq!(stopped.code, Some(1), "{name}, {code}: {stopped:?}");
            fs::remove_dir_all(sandbox.path(format!("only-this-{name}"))).unwrap();
        }
    }
    if is_installed_for_everybody() {
        return;
    }
    let other = LIST.replace("loadline", "loadline-of-others") + "exit 1\n";
    assert_through(&commit_with_script(&sandbox, &repo, "gh", &other));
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
        ("loadline check\n", "has `loadline check`, but is not"),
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

#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_looked_into_is_an_error() {
    use std::os::unix::fs::PermissionsExt;
    let sandbox = Sandbox::new();
    let repo = repo(&sandbox);
    let hooks = repo.join(".git/hooks");
    let set_mode = |mode| fs::set_permissions(&hooks, fs::Permissions::from_mode(mode)).unwrap();
    set_mode(0);
    if fs::read_dir(&hooks).is_ok() {
        eprintln!("skipped, because permissions do not stop root from reading");
        return;
    }
    let run = init_hook(&sandbox, &repo, &[]);
    set_mode(0o755);
    let expected = [".git/hooks/pre-commit, where Git looks for hooks, cannot be looked at: "];
    assert_failure(&run, &expected);
    assert_lacks(&run.stderr, &["There is something"]);
    assert!(!repo.join(HOOK).exists());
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
    let expected = format!("\n- .githooks/pre-commit: {RUNS}");
    assert_not_installed(&sandbox, &repo, &[&expected]);
}

/// Whoever moves the hook of Loadline there has it run in every repository with that folder,
/// so it is a script like any other there, and not one to replace or delete.
#[test]
fn the_hook_of_loadline_in_a_shared_folder_runs_the_check() {
    let sandbox = Sandbox::new();
    let repo = repo_with_hook(&sandbox);
    fs::create_dir(repo.join(".githooks")).unwrap();
    let shared = ".githooks/pre-commit";
    fs::rename(repo.join(HOOK), repo.join(shared)).unwrap();
    sandbox.git(&repo, &["config", "core.hooksPath", ".githooks"]);
    let expected = format!("\n- {shared}: {RUNS}");
    assert_not_installed(&sandbox, &repo, &[&expected]);
    write(&repo, "AGENTS.md", too_long());
    assert_stopped(&commit(&sandbox, &repo, &["--all"]));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(repo.join(shared), fs::Permissions::from_mode(0o644)).unwrap();
        let text = init_hook(&sandbox, &repo, &[]).stdout;
        assert_has(&text, &["has `loadline check`, but is not executable"]);
        assert_lacks(&text, &["delete"]);
    }
}

/// `git config` alone reads the file in this variable, so the setting would seem not to be
/// there, but Git still runs the hooks of the shared folder.
#[test]
fn a_config_for_one_command_does_not_hide_a_shared_folder() {
    let sandbox = Sandbox::new();
    let repo = repo(&sandbox);
    write(&sandbox.path(""), "empty", "");
    fs::create_dir(sandbox.path("shared")).unwrap();
    sandbox.git(&repo, &["config", "core.hooksPath", "../shared"]);
    let mut command = sandbox.loadline(&repo, &["init", "--hook"]);
    let run = run(command.env("GIT_CONFIG", sandbox.path("empty")));
    assert_eq!(run.code, Some(0), "{run:?}");
    assert_has(&run.stdout, &["core.hooksPath is set to `../shared`"]);
    assert_eq!(fs::read_dir(sandbox.path("shared")).unwrap().count(), 0);
    assert!(!repo.join(HOOK).exists());
}

/// Runs `init --hook` with a stand-in for Git, which does this when it is asked for
/// `core.hooksPath`, with `$count` for how often that was, and then what Git does.
#[cfg(unix)]
fn init_with_git_that(sandbox: &Sandbox, repo: &Path, script: &str) -> Run {
    let path = std::env::var_os("PATH").unwrap();
    let real = std::env::split_paths(&path)
        .map(|own| own.join("git"))
        .find(|own| own.is_file())
        .unwrap();
    let folder = sandbox.path("stand-in");
    let text = format!(
        "#!/bin/sh\ncase \"$*\" in *' --get core.hooksPath')\n\
         echo >>'{0}/asked'\ncount=$(($(wc -l <'{0}/asked')))\n{script};;\nesac\n\
         exec '{1}' \"$@\"\n",
        folder.display(),
        real.display()
    );
    write(&folder, "git", text);
    write(&folder, "asked", "");
    allow_running(&folder.join("git"));
    let folders = std::iter::once(folder).chain(std::env::split_paths(&path));
    let mut command = sandbox.loadline(repo, &["init", "--hook"]);
    run(command.env("PATH", std::env::join_paths(folders).unwrap()))
}

/// The promise to write into no other folder must not depend on two commands that agree.
#[cfg(unix)]
#[test]
fn nothing_is_written_elsewhere_if_git_hides_the_setting() {
    let sandbox = Sandbox::new();
    let repo = repo(&sandbox);
    fs::create_dir_all(sandbox.path("shared/hooks")).unwrap();
    for folder in ["../shared", "../shared/hooks", ".git/others"] {
        sandbox.git(&repo, &["config", "core.hooksPath", folder]);
        let run = init_with_git_that(&sandbox, &repo, "exit 1");
        let expected = ["which is not the usual folder of this repository"];
        assert_failure(&run, &expected);
        assert!(!repo.join(folder).join("pre-commit").exists());
        assert!(!repo.join(HOOK).exists());
    }
}

/// Loadline looks once to say what it would do, and again before it does it.
#[cfg(unix)]
#[test]
fn what_changes_in_between_is_noticed() {
    let sandbox = Sandbox::new();
    let repo = repo(&sandbox);
    let expected = [
        "Something else has changed .git/hooks/pre-commit or its folder just now. Try again.",
        "Everything else is done.",
    ];
    let hook = repo.join(HOOK);
    let new_hook = format!("[ $count = 1 ] || echo theirs >'{}'", hook.display());
    assert_failure(&init_with_git_that(&sandbox, &repo, &new_hook), &expected);
    assert_eq!(fs::read_to_string(&hook).unwrap(), "theirs\n");
    fs::remove_file(&hook).unwrap();

    // It is even the usual folder, but it was chosen.
    sandbox.git(&repo, &["config", "core.hooksPath", ".git/hooks"]);
    let new_setting = "[ $count != 1 ] || exit 1";
    assert_failure(&init_with_git_that(&sandbox, &repo, new_setting), &expected);
    assert!(!hook.exists());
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

/// Each manager with a file that shows it, where the lines go, and how they start.
#[test]
fn a_hook_manager_gets_lines_to_add_and_no_hook() {
    let json = "\"pre-commit\": \"loadline check\"\n";
    let yaml = "  - repo: local\n    hooks:\n      - id: loadline\n";
    let cases = [
        (
            ".pre-commit-config.yaml",
            "repos: []\n",
            "pre-commit",
            "dd this below `repos:` in .pre-commit-config.yaml, with",
            yaml,
        ),
        (
            "prek.toml",
            "",
            "prek",
            "dd this at the end of prek.toml:",
            "[[repos]]\nrepo = \"local\"\n\n[[repos.hooks]]\n",
        ),
        (
            "lefthook.yml",
            "",
            "Lefthook",
            "dd this to lefthook.yml, below",
            "pre-commit:\n  jobs:\n",
        ),
        (
            ".config/lefthook.toml",
            "",
            "Lefthook",
            "dd this to .config/lefthook.toml:",
            "[[pre-commit.jobs]]\n",
        ),
        (
            ".lefthook-local.jsonc",
            "{}",
            "Lefthook",
            "dd this to .lefthook-local.jsonc, below",
            "\"pre-commit\": { \"jobs\": [\n",
        ),
        (
            "package.json",
            r#"{"simple-git-hooks": {}}"#,
            "simple-git-hooks",
            "dd this to the hooks of simple-git-hooks in package.json, or",
            json,
        ),
        (
            ".simple-git-hooks.json",
            "{}",
            "simple-git-hooks",
            "dd this to the hooks of simple-git-hooks in .simple-git-hooks.json, or",
            json,
        ),
    ];
    let sandbox = Sandbox::new();
    for (number, (file, contents, name, how, lines)) in cases.into_iter().enumerate() {
        let repo = sandbox.repo(format!("repo-{number}"));
        write(&repo, file, contents);
        let text = set_up(&sandbox, &repo);
        let start = format!("\n1. This repository uses {name}, so no hook was installed. A{how}");
        // The file that somebody edits belongs in the commit too.
        assert_has(&text, &[&start, ", and what else you changed.\n"]);
        assert!(!repo.join(HOOK).exists());
        let printed = lines_after(&text, how);
        assert!(printed.starts_with(lines), "{printed}");
        // Once they are there, it asks where, because only the manager knows that.
        write(&repo, file, contents.to_owned() + &printed);
        let expected = format!(
            "installed. {file} names `loadline check` already. If that is not what runs before a \
             commit, a{how}"
        );
        let text = assert_not_installed(&sandbox, &repo, &[&expected]);
        assert_eq!(lines_after(&text, how), printed);
    }
}

/// Lines for each of these would be too much to keep right.
#[test]
fn a_manager_without_lines_is_named_with_its_file() {
    let sandbox = Sandbox::new();
    for (number, (file, contents, name)) in [
        (".vite-hooks/pre-commit", "vp staged\n", "Vite+"),
        ("package.json", r#"{"gitHooks": {}}"#, "yorkie"),
        (".config/hk.pkl", "", "hk"),
        (".overcommit.yml", "", "Overcommit"),
    ]
    .into_iter()
    .enumerate()
    {
        let repo = sandbox.repo(format!("repo-{number}"));
        write(&repo, file, contents);
        let text = set_up(&sandbox, &repo);
        let have = format!("ave {name} run `loadline check` before a commit, in {file}.\n");
        let start = format!("\n1. This repository uses {name}, so no hook was installed. H{have}");
        assert_has(&text, &[&start]);
        assert!(!repo.join(HOOK).exists());
        write(&repo, file, "run: loadline check\n");
        if file != "package.json" {
            let expected = format!("If that is not what runs before a commit, h{have}");
            assert_not_installed(&sandbox, &repo, &[&expected]);
        }
    }
}

/// Which version of Husky it is does not show for sure, so each has what it needs.
#[test]
fn every_version_of_husky_gets_what_it_needs() {
    let sandbox = Sandbox::new();
    let create = "installed. Create .husky/pre-commit with this:\n";
    let add = "installed. Add this to .husky/pre-commit, above any line that ends";
    let old = "Husky 8 and older also need `#!/bin/sh` as its first line";
    let oldest = "Husky 4 and older do not read that file. For them, add `\"pre-commit\": \
                  \"loadline check\"` to the `hooks` of Husky in ";
    let in_package = &format!("{oldest}package.json instead.");
    let in_file = &format!("{oldest}.huskyrc.json instead.");
    let used = r#"{"devDependencies": {"husky": "^9"}}"#;
    let meta = r#"{"devDependencies": {"husky": "^9"},
                   "peerDependenciesMeta": {"husky": {"optional": true}}}"#;
    let settings = r#"{"devDependencies": {"husky": "^4"}, "husky": {"hooks": {}}}"#;
    for (number, (file, contents, expected, unexpected)) in [
        (".husky/commit-msg", "", [create, old], oldest),
        (".husky/pre-commit", "npm test\n", [add, add], "Husky 8"),
        ("package.json", used, [create, old], oldest),
        ("package.json", meta, [create, old], oldest),
        ("package.json", settings, [create, in_package], "Husky 8"),
        (".huskyrc.json", "{}", [create, in_file], "Husky 8"),
    ]
    .into_iter()
    .enumerate()
    {
        let repo = sandbox.repo(format!("repo-{number}"));
        write(&repo, file, contents);
        let text = set_up(&sandbox, &repo);
        assert_has(&text, &["1. This repository uses Husky, so no hook was "]);
        assert_has(&text, &expected);
        assert_lacks(&text, &[unexpected]);
        assert!(!repo.join(HOOK).exists());
    }
}

/// Where Husky 8 is in use, Git runs the script itself.
#[test]
fn a_folder_of_husky_8_is_like_any_that_was_chosen() {
    let sandbox = Sandbox::new();
    let repo = repo(&sandbox);
    sandbox.git(&repo, &["config", "core.hooksPath", ".husky"]);
    write(&repo, ".husky/_/husky.sh", "");
    let create = "core.hooksPath is set to `.husky` in the config of Git, so no hook was installed. \
                  Create .husky/pre-commit, make it executable with `chmod +x`, and put this into it";
    let text = assert_not_installed(&sandbox, &repo, &[create]);
    assert_lacks(&text, &["uses Husky", "Do one of these"]);
    write(&repo, ".husky/pre-commit", lines_after(&text, create));
    #[cfg(unix)]
    {
        let expected = "installed. .husky/pre-commit has `loadline check`, but is not executable, so \
                        Git ignores it. Make it executable with `chmod +x`.\n";
        assert_not_installed(&sandbox, &repo, &[expected]);
    }
    allow_running(&repo.join(".husky/pre-commit"));
    assert_printed_lines_work(&sandbox, &repo);
    let expected = format!("\n- .husky/pre-commit: {RUNS}");
    assert_not_installed(&sandbox, &repo, &[&expected]);
}

/// Then a bad commit goes through, so nobody may be told that the check runs.
#[test]
fn a_mention_of_the_check_that_no_commit_runs_does_not_count() {
    let sandbox = Sandbox::new();
    let scripts = r#"{"scripts": {"docs": "loadline check"}, "simple-git-hooks": {}}"#;
    let push = "pre-push:\n  jobs:\n    - run: loadline check\n";
    let not_here = ".husky/pre-commit has `loadline check`, but Git does not run that script in this \
                    clone. Set up Husky here, usually with `npm install`.";
    let chosen = "Create .githooks/pre-commit, make it executable";
    for (number, (file, contents, hooks_path, expected)) in [
        (
            "package.json",
            scripts,
            "",
            "names `loadline check` already",
        ),
        ("lefthook.yml", push, "", "names `loadline check` already"),
        (".husky/pre-commit", "loadline check\n", "", not_here),
        (
            ".husky/pre-commit",
            "loadline check\n",
            ".husky/_",
            not_here,
        ),
        (
            ".husky/pre-commit",
            "loadline check\n",
            ".githooks",
            not_here,
        ),
        (".husky/pre-commit", "loadline check\n", ".githooks", chosen),
    ]
    .into_iter()
    .enumerate()
    {
        let repo = sandbox.repo(format!("repo-{number}"));
        write(&repo, file, contents);
        if !hooks_path.is_empty() {
            sandbox.git(&repo, &["config", "core.hooksPath", hooks_path]);
        }
        let text = set_up(&sandbox, &repo);
        assert_has(&text, &[expected]);
        assert_lacks(&text, &[RUNS.trim_end()]);
        sandbox.git(&repo, &["add", "."]);
        write(&repo, "AGENTS.md", too_long());
        assert_through(&commit(&sandbox, &repo, &["--all"]));
    }
}

/// Everybody else has the file, and the manager.
#[test]
fn a_manager_that_a_sparse_checkout_left_out_counts() {
    let sandbox = Sandbox::new();
    let repo = repo(&sandbox);
    write(&repo, "lefthook.yml", "");
    write(&repo, ".husky/pre-commit", "");
    sandbox.commit(&repo);
    let args = ["sparse-checkout", "set", "--no-cone", "/*", "!lefthook.yml"];
    sandbox.git(&repo, &[&args[..], &["!.husky"]].concat());
    assert!(!repo.join("lefthook.yml").exists() && !repo.join(".husky").exists());
    let expected = [
        "uses Husky and Lefthook, so no hook was installed.",
        "Add this to .husky/pre-commit, above",
    ];
    assert_not_installed(&sandbox, &repo, &expected);
}

/// With a copy of the long key for each short one, this small file would take 400 MB. The limit
/// makes that fail early, so that it never takes much. macOS does not have such a limit.
#[cfg(target_os = "linux")]
#[test]
fn a_long_key_with_many_below_it_takes_little_memory() {
    let sandbox = Sandbox::new();
    let repo = repo(&sandbox);
    let below = r#""b":1,"#.repeat(40_000);
    let package = format!(r#"{{"{}":{{{below}"c":1}}}}"#, "k".repeat(10_000));
    write(&repo, "package.json", package);
    let mut limited = sandbox.command("sh", &repo);
    let script = "ulimit -v 200000 && exec \"$0\" init --hook --dry-run";
    let run = run(limited.args(["-c", script, env!("CARGO_BIN_EXE_loadline")]));
    assert_eq!(run.code, Some(0), "{run:?}");
    assert_has(&run.stdout, &["pre-commit: "]);
}

/// These are not the files of a manager, but look a little like them.
#[test]
fn other_files_do_not_keep_the_hook_away() {
    let sandbox = Sandbox::new();
    let repo = repo(&sandbox);
    let package = r#"{"scripts": {"prepare": "husky"}, "keywords": ["simple-git-hooks"],
                      "peerDependenciesMeta": {"husky": {"optional": true}}}"#;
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
    // This can only be version 9.
    assert_lacks(&text, &["core.hooksPath", "Husky 8", "Husky 4"]);
    let lines = lines_after(&text, create);
    write(&repo, "web/.husky/pre-commit", lines);
    sandbox.git(&repo, &["add", "."]);
    assert_printed_lines_work(&sandbox, &repo);
    let expected = format!("\n- web/.husky/pre-commit: {RUNS}");
    assert_not_installed(&sandbox, &repo, &[&expected]);
    // The one of Vite+ is the same.
    fs::rename(repo.join("web/.husky"), repo.join("web/.vite-hooks")).unwrap();
    fs::remove_file(repo.join("package.json")).unwrap();
    sandbox.git(&repo, &["config", "core.hooksPath", "web/.vite-hooks/_"]);
    let expected = format!("\n- web/.vite-hooks/pre-commit: {RUNS}");
    assert_not_installed(&sandbox, &repo, &[&expected]);
    write(&repo, "web/.vite-hooks/pre-commit", "vp staged\n");
    let expected = "uses Vite+, so no hook was installed. Have Vite+ run `loadline check` before a \
                    commit, in web/.vite-hooks/pre-commit.\n";
    assert_not_installed(&sandbox, &repo, &[expected]);
}

#[test]
fn several_managers_are_all_named() {
    let sandbox = Sandbox::new();
    let repo = repo_with_hook(&sandbox);
    write(&repo, ".pre-commit-config.yaml", "repos: []\n");
    write(&repo, "lefthook.yml", "");
    // This is the same one again.
    write(&repo, "lefthook-local.toml", "");
    let expected = [
        "This repository uses pre-commit and Lefthook, so no hook was installed. Do one of these",
        "\n   Add this below `repos:` in .pre-commit-config.yaml",
        "\n   Add this to lefthook.yml",
        "Then delete .git/hooks/pre-commit, which `loadline init --hook` installed before.",
    ];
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
