//! Temporary Git repositories, and a way to run Loadline in them without the
//! settings of the person or machine running the tests.

// Each file of tests is a crate of its own, and few use all of this.
#![allow(dead_code)]

pub mod logs;

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use tempfile::TempDir;

/// A temporary folder that Git treats as the whole file system.
pub struct Sandbox {
    folder: TempDir,
}

/// What a user would see after running a command.
#[derive(Debug)]
pub struct Run {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl Sandbox {
    pub fn new() -> Self {
        let folder = tempfile::tempdir().expect("a temporary folder should be created");
        fs::create_dir(folder.path().join("home")).unwrap();
        Self { folder }
    }

    pub fn path(&self, relative: impl AsRef<Path>) -> PathBuf {
        self.folder.path().join(relative)
    }

    /// Creates a repository with no commits, in a folder with this name.
    pub fn repo(&self, name: impl AsRef<OsStr>) -> PathBuf {
        let repo = self.path(Path::new(name.as_ref()));
        fs::create_dir(&repo).unwrap();
        self.git(&repo, &["init", "--quiet"]);
        repo
    }

    /// Runs Git, which must succeed, and returns what it printed.
    pub fn git(&self, folder: &Path, args: &[&str]) -> String {
        let output = self
            .command("git", folder)
            .args(args)
            .output()
            .expect("Git should run");
        assert!(output.status.success(), "git {args:?}: {output:?}");
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    /// Commits everything in a repository.
    pub fn commit(&self, repo: &Path) {
        self.git(repo, &["add", "."]);
        let identity = ["-c", "user.name=Test", "-c", "user.email=test@example.com"];
        let commit = ["commit", "--quiet", "--message=Test"];
        self.git(repo, &[&identity[..], &commit[..]].concat());
    }

    /// Loadline, ready to run in a folder. Add to it to change its environment.
    pub fn loadline(&self, folder: &Path, args: &[&str]) -> Command {
        let mut command = self.command(env!("CARGO_BIN_EXE_loadline"), folder);
        command.args(args);
        command
    }

    /// Git with the same settings, for a command that may fail.
    pub fn command(&self, program: &str, folder: &Path) -> Command {
        let mut command = Command::new(program);
        command.current_dir(folder);
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("GIT_") {
                command.env_remove(name);
            }
        }
        let home = self.path("home");
        command
            .env("HOME", &home)
            .env("XDG_CONFIG_HOME", &home)
            .env("GIT_CONFIG_GLOBAL", home.join("gitconfig"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            // The temporary folder might itself be inside a repository.
            .env("GIT_CEILING_DIRECTORIES", self.folder.path());
        command
    }
}

pub fn run(command: &mut Command) -> Run {
    let output = command.output().expect("the command should run");
    Run::from(output)
}

impl From<Output> for Run {
    fn from(output: Output) -> Self {
        Self {
            code: output.status.code(),
            stdout: String::from_utf8(output.stdout).expect("stdout should be UTF-8"),
            stderr: String::from_utf8(output.stderr).expect("stderr should be UTF-8"),
        }
    }
}

/// Writes a file, given its path from the top, and creates the folders it needs.
pub fn write(repo: &Path, path: impl AsRef<Path>, contents: impl AsRef<[u8]>) {
    let path = repo.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

pub fn check(sandbox: &Sandbox, folder: &Path) -> Run {
    run(&mut sandbox.loadline(folder, &["check"]))
}

/// Asserts that the report is exactly this one line, with nothing on stderr.
#[track_caller]
pub fn assert_ok(run: &Run, line: &str) {
    assert_eq!(run.stdout, format!("{line}\n"));
    assert_eq!(run.stderr, "");
    assert_eq!(run.code, Some(0));
}

/// Asserts that the check failed, and that its first line names each of these.
#[track_caller]
pub fn assert_problem(run: &Run, expected: &[&str]) {
    let first = run.stdout.lines().next().unwrap_or_default();
    for text in expected {
        assert!(first.contains(text), "{text:?} is not in {first:?}");
    }
    assert_eq!(run.stderr, "");
    assert_eq!(run.code, Some(1));
}

/// Asserts that nothing was reported, and that the error has each of these.
#[track_caller]
pub fn assert_failure(run: &Run, expected: &[&str]) {
    for text in expected {
        assert!(run.stderr.contains(text), "{text:?} is not in {run:?}");
    }
    assert!(run.stderr.starts_with("error: "), "{run:?}");
    assert_eq!(run.stdout, "");
    assert_eq!(run.code, Some(2));
}
