//! Finds the files changed on this branch, without the network and without
//! running any program that the repository names.
//!
//! Every file is compared through the index: the index with an older commit,
//! which only reads Git's own data, and the files on disk with the index.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::{Command, Output};

use super::{
    DiscoverError, FilePath, Repo, git, is_on_network, lines, ls_files, path_from_bytes, records,
    run_git,
};
use crate::text::{count, list, list_in_words, printable};

/// The remotes that usually hold the default branch, in the order they are named.
/// In a fork, either may be the one that is up to date.
const REMOTES: [&str; 2] = ["origin", "upstream"];
/// Usual names of a default branch, for when Git has not recorded which it is.
const BRANCHES: [&str; 3] = ["main", "master", "trunk"];

/// Holds an empty value for Git to read as a setting.
const EMPTY: &str = "LOADLINE_EMPTY";

/// The files changed on this branch. All its text is safe to print.
#[derive(Debug)]
pub struct Changed {
    /// Every path that differs from what it was compared with, in order and once
    /// each. Some may no longer exist, and one may be the folder of a submodule.
    /// A file may be here although only its date has changed.
    pub paths: Vec<FilePath>,
    /// Completes "compared with", such as "the last commit".
    pub compared_with: String,
    /// What could not be compared, or was compared with something less exact, as
    /// sentences. Show them all, because changes may be missing.
    pub gaps: Vec<String>,
}

/// A branch, or a remote's `HEAD`, as Git lists it.
struct Reference {
    /// In full, such as `refs/heads/main`.
    name: String,
    /// The branch that a `HEAD` stands for, or nothing.
    target: String,
    commit: String,
    is_current: bool,
}

/// A commit to compare the index with, and how to describe it.
struct Base {
    commit: String,
    description: String,
    /// What a comparison with this commit leaves out or gets wrong.
    gap: Option<String>,
}

impl Repo {
    /// Every path that differs between the point where this branch left the
    /// default branch and the files on disk: committed, staged, not staged, or
    /// untracked and not ignored. Both names of a renamed file are included.
    ///
    /// If something cannot be compared, the rest is still given, and `gaps` says
    /// what is missing, without repeating `git_warnings`. This fails only if Git can
    /// compare nothing.
    pub fn changed(&self) -> Result<Changed, DiscoverError> {
        let head = run_git(&["show-ref", "--verify", "--hash", "HEAD"])?;
        if !head.status.success() {
            let mut paths = self.files.clone();
            paths.extend(self.deleted.iter().cloned().map(FilePath));
            paths.sort();
            return Ok(Changed {
                paths,
                compared_with: "nothing, because Git found no commit on this branch".to_owned(),
                gaps: Vec::new(),
            });
        }
        let head = first_line(&head.stdout);

        let mut gaps = Vec::new();
        let mut paths: BTreeSet<_> = self.untracked.iter().cloned().collect();
        let committed = compare_with_commits(&head, &mut gaps)?;
        let on_disk = compare_files_on_disk();
        for output in committed.iter().map(|(output, _)| output).chain(&on_disk) {
            paths.extend(
                records(&output.stdout)
                    .filter_map(path_from_bytes)
                    .map(FilePath),
            );
            // Git goes on after some errors, such as a folder it may not read.
            let message = String::from_utf8_lossy(&output.stderr);
            // What it said before, while it listed the files, is in `git_warnings`.
            let said = lines(&message).filter(|line| !self.warnings.contains(line));
            let said: Vec<_> = said.collect();
            if !said.is_empty() {
                let said = list(&said, String::clone);
                gaps.push(format!("While comparing, Git said: {said}"));
            }
        }
        if let Err(reason) = on_disk {
            if committed.is_none() {
                return Err(DiscoverError::Git(reason));
            }
            gaps.push(format!(
                "Changes that are not staged are not included, because Git could not compare the \
                 files on disk: {}",
                one_line(&reason)
            ));
        }
        self.add_files_git_skips(&mut paths, &mut gaps)?;

        let compared_with = committed.map_or_else(
            || "what is staged".to_owned(),
            |(_, description)| description,
        );
        Ok(Changed {
            paths: paths.into_iter().collect(),
            compared_with,
            gaps,
        })
    }

    /// Git can be told to assume that a file has not changed, and then does not
    /// look at it. Such a file is a change if it is gone, and a gap if not.
    fn add_files_git_skips(
        &self,
        paths: &mut BTreeSet<FilePath>,
        gaps: &mut Vec<String>,
    ) -> Result<(), DiscoverError> {
        let output = ls_files(&["-v"])?;
        let mut unknown = Vec::new();
        let mut options = BTreeSet::new();
        let mut left_out = Vec::new();
        for record in records(&output.stdout) {
            // Each record is "<tag> <path>". The tag is in lower case for "assume
            // unchanged", and is an S for "skip the working tree", or both.
            let [tag, b' ', path @ ..] = record else {
                continue;
            };
            let is_assumed = tag.is_ascii_lowercase();
            let is_skipped = tag.eq_ignore_ascii_case(&b's');
            if !is_assumed && !is_skipped {
                continue;
            }
            let Some(path) = path_from_bytes(path) else {
                continue;
            };
            // These also hold submodules, and files that have become folders.
            let is_gone = self.deleted.contains(&path)
                && (is_on_network(&path) || !self.root.join(&path).is_dir());
            let path = FilePath(path);
            if is_gone && is_skipped {
                left_out.push(path);
            } else if is_gone {
                paths.insert(path);
            } else if !paths.contains(&path) {
                unknown.push(path);
                options.extend(is_assumed.then_some("--no-assume-unchanged"));
                options.extend(is_skipped.then_some("--no-skip-worktree"));
            }
        }
        // A sparse checkout leaves files out on purpose, and marks them like this.
        if !left_out.is_empty() && !is_sparse_checkout() {
            paths.extend(left_out);
        }
        if !unknown.is_empty() {
            // Git applies only the first of these options in one command.
            let commands: Vec<_> = options
                .iter()
                .map(|option| format!("`git update-index {option} <file>`"))
                .collect();
            gaps.push(format!(
                "Changes that are not staged are not included for {}, because Git was told to \
                 assume that nothing changes there: {}. Undo that with {}.",
                count(unknown.len(), "file"),
                list(&unknown, FilePath::to_string),
                commands.join(" and ")
            ));
        }
        Ok(())
    }
}

fn is_sparse_checkout() -> bool {
    read_config(&["--type=bool", "--get", "core.sparseCheckout"])
        .is_ok_and(|value| value.trim_ascii() == b"true")
}

/// Compares the index with the best commit that Git can read, and describes that
/// commit. Nothing if it can read none.
fn compare_with_commits(
    head: &str,
    gaps: &mut Vec<String>,
) -> Result<Option<(Output, String)>, DiscoverError> {
    let mut bases = Vec::from_iter(find_base(head, gaps)?);
    if bases.iter().all(|base| base.commit != head) {
        bases.push(Base {
            commit: head.to_owned(),
            description: "the last commit".to_owned(),
            gap: Some("Changes in the commits of this branch are not included.".to_owned()),
        });
    }
    for base in bases {
        // With --cached, this reads no file on disk. The option for submodules
        // beats any setting that would leave them out.
        let output = run_git(&[
            "diff-index",
            "--cached",
            "--name-only",
            "-z",
            "--no-renames",
            "--ignore-submodules=dirty",
            &base.commit,
            "--",
        ])?;
        if output.status.success() {
            gaps.extend(base.gap);
            return Ok(Some((output, base.description)));
        }
        gaps.push(format!(
            "Git could not compare with {}: {}",
            base.description,
            explain(&output)
        ));
    }
    gaps.push("Changes that are committed or staged are not included.".to_owned());
    Ok(None)
}

/// The commit where this branch left the default branch, or the nearest thing to
/// it. If there is none, `gaps` says why.
fn find_base(head: &str, gaps: &mut Vec<String>) -> Result<Option<Base>, DiscoverError> {
    // One line for each. No name can contain a new line or a zero byte.
    let format = "--format=%(objectname)%00%(HEAD)%00%(symref)%00%(refname)";
    let listed = run_git(&["for-each-ref", format, "refs/heads", "refs/remotes"])?;
    if !listed.status.success() {
        gaps.push(format!(
            "The default branch is not known, because Git could not list the branches: {}",
            explain(&listed)
        ));
        return Ok(None);
    }
    // Git leaves out a branch that it cannot read, and goes on.
    if !listed.stderr.trim_ascii().is_empty() {
        gaps.push(format!(
            "The wrong branch may have been taken as the default one, because Git said while \
             listing them: {}",
            explain(&listed)
        ));
    }
    let references = parse_references(&String::from_utf8_lossy(&listed.stdout));
    let defaults = default_branches(&references);
    let Some(first) = defaults.first() else {
        let [others @ .., last] = BRANCHES;
        gaps.push(format!(
            "No default branch was found: no remote has a HEAD, and there is no {} or {last}.{}",
            others.join(", "),
            advise_fetching_a_default_branch()
        ));
        return Ok(None);
    };
    let name = first.short_name();
    if first.is_current {
        return Ok(Some(Base {
            commit: head.to_owned(),
            description: format!("the last commit, because {name} is the default branch"),
            gap: None,
        }));
    }

    // Only hashes are given to Git, so no name can be read as an option or as
    // something else with the same name. With several branches, Git finds the
    // nearest commit that any of them shares with this one.
    let mut question = vec!["merge-base", head];
    question.extend(defaults.iter().map(|branch| branch.commit.as_str()));
    let answer = run_git(&question)?;
    if answer.status.success() {
        let commit = first_line(&answer.stdout);
        let short = commit.get(..10).unwrap_or(&commit);
        // The main branch of a fork is often only behind that of the original, and
        // then nothing is missed.
        let is_stale_fork = match defaults[..] {
            [origin, upstream] => is_ancestor(&origin.commit, &upstream.commit)? == Some(true),
            _ => false,
        };
        let (mut sharing, mut lacking) = (Vec::new(), Vec::new());
        for branch in &defaults {
            if is_ancestor(&commit, &branch.commit)? == Some(false) {
                lacking.push(branch.short_name());
            } else {
                sharing.push(branch.short_name());
            }
        }
        let gap = (!lacking.is_empty() && !is_stale_fork).then(|| {
            format!(
                "Commit {short} is not in {}, which shares at most an older one with this branch. \
                 Changes between the two are not included.",
                list_in_words(&lacking, String::clone)
            )
        });
        let sharing = list_in_words(&sharing, String::clone);
        return Ok(Some(Base {
            description: format!("{short}, the last commit shared with {sharing}"),
            commit,
            gap,
        }));
    }
    let reason = if answer.status.code() == Some(1) {
        let shallow = run_git(&["rev-parse", "--is-shallow-repository"])?;
        if shallow.stdout.trim_ascii() == b"true" {
            "this clone is shallow and lacks the commit they share. `git fetch --unshallow` gets it"
                .to_owned()
        } else {
            "they share no commit".to_owned()
        }
    } else {
        explain(&answer)
    };
    Ok(Some(Base {
        commit: first.commit.clone(),
        description: format!("the latest commit of {name} in this clone"),
        gap: Some(format!(
            "The point where this branch left {name} is not known, so files that changed only on \
             {name} may be listed too: {reason}"
        )),
    }))
}

/// Whether one commit is another or came before it, or nothing if Git cannot say.
fn is_ancestor(older: &str, newer: &str) -> Result<Option<bool>, DiscoverError> {
    let answer = run_git(&["merge-base", "--is-ancestor", older, newer])?;
    Ok(match answer.status.code() {
        Some(0) => Some(true),
        Some(1) => Some(false),
        _ => None,
    })
}

/// How to get the default branch from `origin`, or else from the first remote.
/// Nothing if there is no remote.
fn advise_fetching_a_default_branch() -> String {
    // `git remote` would also list one that has settings but no address.
    let addresses = read_config(&["--name-only", "-z", "--get-regexp", r"^remote\..*\.url$"]);
    let addresses = String::from_utf8(addresses.unwrap_or_default()).unwrap_or_default();
    let names: Vec<_> = addresses
        .split('\0')
        .filter_map(|setting| setting.strip_prefix("remote.")?.strip_suffix(".url"))
        // People paste this into a shell, to which other characters may matter.
        .filter(|name| {
            let is_plain = |letter: char| letter.is_ascii_alphanumeric() || "-_./".contains(letter);
            !name.is_empty() && !name.starts_with('-') && name.chars().all(is_plain)
        })
        .collect();
    let origin = names.iter().find(|&&name| name == REMOTES[0]);
    let Some(name) = origin.or(names.first()) else {
        return String::new();
    };
    format!(
        " If {name} has one, run `git remote set-branches --add {name} <branch>`, `git fetch \
         {name}` and `git remote set-head {name} <branch>`."
    )
}

/// Compares the files on disk with the index.
///
/// If the size and dates of a file match, but it is as new as the index, Git
/// compares its contents, and would first run a filter that the config names
/// (E-083). So every filter is replaced by an empty one, which Git does not run.
/// It opens a submodule only to read which commit is checked out.
fn compare_files_on_disk() -> Result<Output, String> {
    let output = without_filters()?
        .args(["diff-files", "--name-only", "-z", "--no-renames"])
        .args(["--ignore-submodules=dirty", "--"])
        .output()
        .map_err(|error| error.to_string())?;
    if output.status.success() {
        Ok(output)
    } else {
        Err(explain(&output))
    }
}

/// Like `git()`, but with every filter in the config switched off.
fn without_filters() -> Result<Command, String> {
    let listed = read_config(&["--name-only", "-z", "--get-regexp", r"^filter\."])?;
    // Each is "filter.<name>.<key>". The name may be empty, or have dots in it.
    let names: BTreeSet<_> = records(&listed)
        .filter_map(|setting| setting.rsplitn(2, |&byte| byte == b'.').nth(1))
        .filter(|&name| name != b"filter")
        .collect();
    let mut command = git();
    command.env(EMPTY, "");
    for name in names {
        let name = path_from_bytes(name)
            .map(PathBuf::into_os_string)
            .ok_or("the name of a filter in Git's config is not valid Unicode")?;
        // An empty `required` means false. Otherwise Git would stop, because a
        // filter it needs does nothing.
        for key in ["clean", "process", "required"] {
            // Unlike `-c`, this allows a name with `=`. Unlike GIT_CONFIG_COUNT,
            // nothing in the environment beats it, and a version of Git that
            // does not know it stops instead of running the filter.
            let mut setting = OsString::from("--config-env=");
            setting.push(&name);
            setting.push(format!(".{key}={EMPTY}"));
            command.arg(setting);
        }
    }
    Ok(command)
}

/// What `git config` prints, which is nothing if there is no such setting.
fn read_config(question: &[&str]) -> Result<Vec<u8>, String> {
    let output = git()
        .arg("config")
        .args(question)
        // Names a file for this command alone to read, in place of the config
        // that every other command uses.
        .env_remove("GIT_CONFIG")
        .output()
        .map_err(|error| error.to_string())?;
    // 1 means that there is none.
    if matches!(output.status.code(), Some(0 | 1)) {
        Ok(output.stdout)
    } else {
        Err(explain(&output))
    }
}

fn parse_references(listed: &str) -> Vec<Reference> {
    let parse = |line: &str| {
        let mut fields = line.splitn(4, '\0');
        Some(Reference {
            commit: fields.next()?.to_owned(),
            is_current: fields.next()? == "*",
            target: fields.next()?.to_owned(),
            name: fields.next()?.to_owned(),
        })
    };
    listed.lines().filter_map(parse).collect()
}

/// The default branch as each of the usual remotes has it. If they have none, as
/// one other remote has it, and if none does, the local one.
///
/// A local branch does not count if there is a remote one. If it is ahead, its
/// commits have not been pushed, so they may belong to this branch. Taking it
/// into account could hide them.
fn default_branches(references: &[Reference]) -> Vec<&Reference> {
    let find = |name: &str| references.iter().find(|reference| reference.name == name);
    let usual = |folder: &str| {
        let find = |branch| find(&format!("{folder}/{branch}"));
        BRANCHES.iter().find_map(find)
    };
    let of_remote = |remote: &str| {
        let folder = format!("refs/remotes/{remote}");
        find(&format!("{folder}/HEAD")).or_else(|| usual(&folder))
    };

    let found: Vec<_> = REMOTES.into_iter().filter_map(of_remote).collect();
    if !found.is_empty() {
        return found;
    }
    // The name of a remote may contain a slash, which only a HEAD can show.
    let remotes: BTreeSet<_> = references
        .iter()
        .filter_map(|reference| reference.name.strip_prefix("refs/remotes/"))
        .filter_map(|name| name.strip_suffix("/HEAD").or(name.split('/').next()))
        .collect();
    let other = remotes.into_iter().find_map(of_remote);
    other.or_else(|| usual("refs/heads")).into_iter().collect()
}

impl Reference {
    /// Such as `main` or `origin/main`, safe to print.
    fn short_name(&self) -> String {
        let name = if self.target.is_empty() {
            &self.name
        } else {
            &self.target
        };
        let short = ["refs/heads/", "refs/remotes/"]
            .iter()
            .find_map(|folder| name.strip_prefix(folder));
        printable(short.unwrap_or(name))
    }
}

fn first_line(output: &[u8]) -> String {
    let output = String::from_utf8_lossy(output);
    output.lines().next().unwrap_or_default().to_owned()
}

/// Git's own explanation of why a command failed, on one line and safe to print.
fn explain(output: &Output) -> String {
    let message = one_line(&String::from_utf8_lossy(&output.stderr));
    if message.is_empty() {
        format!("it stopped without a message ({})", output.status)
    } else {
        message
    }
}

fn one_line(message: &str) -> String {
    lines(message).collect::<Vec<_>>().join(" ")
}
