//! Finds the name of every file that a folder has, here or in any branch.

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::Stdio;
use std::thread;

use super::{DiscoverError, MAX_SIZE, Repo, git, is_absent, lines, run_git};
use crate::text::{list_in_words, printable};

/// How often Git may stop at an object that it lacks and be started again. Some
/// versions do so in a partial clone, and starting it is slow.
const MOST_STARTS: usize = 20;
/// How many folders below the one asked about may be in each other. Git is started
/// once for each level, and a branch from a stranger can have any number of them.
const MOST_LEVELS: usize = 50;

/// The names of files in a folder and those below it.
#[derive(Default)]
pub struct Names {
    /// Each name once, without its folder, in no order. Bytes that are not Unicode
    /// are replaced.
    pub all: HashSet<String>,
    /// What could not be looked at, as sentences that are safe to print. Show them
    /// all, because names may be missing.
    pub gaps: Vec<String>,
}

/// Folders to look at next, by the object that holds each: how many parts of the
/// path have been followed, and the branches that have it, by their position.
type Folders = HashMap<(String, usize), HashSet<usize>>;

/// The names of branches, and the last commit of each with their positions.
type Branches = (Vec<String>, HashMap<String, Vec<usize>>);

impl Repo {
    /// Finds every name that a file in a folder has: on disk, even if Git ignores
    /// it, in the index, and in the last commit of every branch, local or
    /// remote-tracking, and of a detached `HEAD`. It uses no network.
    ///
    /// The folder is a path from the top with forward slashes. It need not exist.
    pub fn names_in(&self, folder: &str) -> Result<Names, DiscoverError> {
        let mut names = Names::default();
        let listed = self.files.iter().chain(&self.left_out).map(AsRef::as_ref);
        let listed = listed.chain(self.absent());
        names.add(listed.filter(|path| path.starts_with(folder)));
        // Only here can a file be that Git ignores.
        match self.root.join(folder).read_dir() {
            Ok(entries) => {
                let entries: Vec<_> = entries.flatten().map(|entry| entry.path()).collect();
                names.add(entries.iter().map(|path| path.as_path()));
            }
            Err(error) if is_absent(&error) => {}
            Err(error) => names.gaps.push(format!(
                "{} cannot be looked at, so a file there may have this ID too: {}.",
                printable(folder),
                printable(&error.to_string())
            )),
        }
        names.add_branches(folder)?;
        Ok(names)
    }
}

impl Names {
    fn add<'p>(&mut self, paths: impl Iterator<Item = &'p Path>) {
        let names = paths
            .filter_map(Path::file_name)
            .map(OsStr::to_string_lossy);
        self.all.extend(names.map(|name| name.into_owned()));
    }

    /// Reads the folders of every branch straight from Git's objects. Nothing on disk
    /// is compared, so no program that the config names can run (E-083). Most
    /// branches share most folders, and each is read only once.
    fn add_branches(&mut self, folder: &str) -> Result<(), DiscoverError> {
        let (branches, commits) = self.list_branches()?;
        let parts: Vec<_> = folder.split('/').map(str::as_bytes).collect();
        let mut unreadable = HashSet::new();
        let mut seen = HashSet::new();
        let mut next: Folders = commits
            .into_iter()
            .map(|(commit, own)| ((format!("{commit}^{{tree}}"), 0), HashSet::from_iter(own)))
            .collect();
        for _ in 0..=parts.len() + MOST_LEVELS {
            if next.is_empty() {
                break;
            }
            let folders: Vec<_> = std::mem::take(&mut next).into_iter().collect();
            let questions: Vec<_> = folders.iter().map(|((tree, _), _)| &**tree).collect();
            read_trees(&questions, |index, tree| {
                let ((_, depth), own) = &folders[index];
                let Some(tree) = tree else {
                    unreadable.extend(own.iter().copied());
                    return;
                };
                for entry in tree.entries() {
                    let depth = match parts.get(*depth) {
                        Some(&part) if part != entry.name => continue,
                        Some(_) => depth + 1,
                        None if !entry.is_folder => {
                            let name = String::from_utf8_lossy(entry.name);
                            if !self.all.contains(&*name) {
                                self.all.insert(name.into_owned());
                            }
                            continue;
                        }
                        None => *depth,
                    };
                    if entry.is_folder {
                        let key = (entry.object(), depth);
                        if !seen.contains(&key) {
                            next.entry(key).or_default().extend(own);
                        }
                    }
                }
            })
            .map_err(|error| DiscoverError::Io("run Git", error))?;
            seen.extend(next.keys().cloned());
        }
        let mut too_deep: Vec<_> = next.into_values().flatten().collect();
        if !too_deep.is_empty() {
            too_deep.sort_unstable();
            too_deep.dedup();
            self.gaps.push(format!(
                "Some folders in {} are more than {MOST_LEVELS} deep in {}, and were not looked at, \
                 so a record there may have this ID too.",
                printable(folder),
                list_in_words(&too_deep, |&index| printable(&branches[index]))
            ));
        }
        let mut unreadable: Vec<_> = unreadable.into_iter().collect();
        unreadable.sort_unstable();
        if let Some(&first) = unreadable.first() {
            let named = list_in_words(&unreadable, |&index| printable(&branches[index]));
            self.gaps.push(format!(
                "Git could not read the files of {named}, so a record there may have this ID too. \
                 In a partial clone, `git ls-tree -r` with the name of a branch, such as {}, gets \
                 what is missing.",
                printable(&branches[first])
            ));
        }
        Ok(())
    }

    /// Lists every branch, and each commit once.
    fn list_branches(&mut self) -> Result<Branches, DiscoverError> {
        // Every line has a hash, which has no spaces, and a name.
        let head = run_git(&["show-ref", "--verify", "HEAD"])?;
        let format = "--format=%(objectname) %(refname)";
        let listed = run_git(&["for-each-ref", format, "refs/heads", "refs/remotes"])?;
        // Git leaves out a branch that it cannot read, and goes on.
        let said: Vec<_> = lines(&String::from_utf8_lossy(&listed.stderr)).collect();
        if !said.is_empty() || !listed.status.success() {
            let said = if said.is_empty() {
                listed.status.to_string()
            } else {
                list_in_words(&said, String::clone)
            };
            self.gaps.push(format!(
                "A branch may have a record with this ID too, because Git said while listing the \
                 branches: {said}"
            ));
        }
        let mut branches = Vec::new();
        let mut commits: HashMap<String, Vec<usize>> = HashMap::new();
        let text = [head.stdout, listed.stdout].concat();
        for line in String::from_utf8_lossy(&text).lines() {
            let Some((commit, name)) = line.split_once(' ') else {
                continue;
            };
            let short = ["refs/heads/", "refs/remotes/"]
                .iter()
                .find_map(|folder| name.strip_prefix(folder));
            commits
                .entry(commit.to_owned())
                .or_default()
                .push(branches.len());
            branches.push(short.unwrap_or(name).to_owned());
        }
        Ok((branches, commits))
    }
}

/// A folder as Git stores it.
struct Tree {
    contents: Vec<u8>,
    /// The bytes in each hash, which depend on the repository.
    hash_length: usize,
}

struct Entry<'t> {
    name: &'t [u8],
    hash: &'t [u8],
    is_folder: bool,
}

impl Entry<'_> {
    /// The name of its object, as Git takes it.
    fn object(&self) -> String {
        self.hash.iter().map(|byte| format!("{byte:02x}")).collect()
    }
}

impl Tree {
    /// Each entry is "<mode> <name>", a zero byte and a hash.
    fn entries(&self) -> impl Iterator<Item = Entry<'_>> {
        let mut rest = &self.contents[..];
        std::iter::from_fn(move || {
            let space = rest.iter().position(|&byte| byte == b' ')?;
            let end = rest.iter().position(|&byte| byte == 0)?;
            let name = rest.get(space + 1..end)?;
            let hash = rest.get(end + 1..end + 1 + self.hash_length)?;
            let is_folder = &rest[..space] == b"40000";
            rest = &rest[end + 1 + self.hash_length..];
            Some(Entry {
                name,
                hash,
                is_folder,
            })
        })
    }
}

/// Asks Git for these folders, and gives each to `take` with its position, or
/// nothing in place of one that cannot be read.
fn read_trees(questions: &[&str], mut take: impl FnMut(usize, Option<Tree>)) -> io::Result<()> {
    let mut next = 0;
    for _ in 0..MOST_STARTS {
        if next == questions.len() {
            return Ok(());
        }
        next += read_until_git_stops(&questions[next..], |index, tree| take(next + index, tree))?;
        // It stopped at an object that it lacks.
        if next < questions.len() {
            take(next, None);
            next += 1;
        }
    }
    (next..questions.len()).for_each(|index| take(index, None));
    Ok(())
}

/// The same, but Git may stop early. Returns how many it answered.
fn read_until_git_stops(
    questions: &[&str],
    mut take: impl FnMut(usize, Option<Tree>),
) -> io::Result<usize> {
    let mut child = git()
        .args(["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let (stdin, stdout) = (child.stdin.take(), child.stdout.take());
    let answered = thread::scope(|scope| {
        // Git answers while it reads, so both must go on at the same time.
        scope.spawn(move || {
            // This fails only if Git has stopped, and then answers are missing.
            stdin.map(|mut stdin| stdin.write_all((questions.join("\n") + "\n").as_bytes()))
        });
        let mut answers = BufReader::new(stdout?);
        let mut answered = 0;
        while answered < questions.len() {
            let Some(tree) = read_answer(&mut answers) else {
                break;
            };
            take(answered, tree);
            answered += 1;
        }
        Some(answered)
    });
    child.wait()?;
    Ok(answered.unwrap_or(0))
}

/// Reads one answer: a line, and what the object holds if there is one. Nothing if
/// Git has stopped, or must be stopped because the object is not a folder, whatever
/// the one above it says, or is larger than any file that Loadline reads.
fn read_answer(answers: &mut impl BufRead) -> Option<Option<Tree>> {
    let mut line = Vec::new();
    answers.read_until(b'\n', &mut line).ok()?;
    let line = String::from_utf8_lossy(line.strip_suffix(b"\n")?).into_owned();
    // "<object> <type> <size>", or "<question> missing".
    let mut words = line.split(' ');
    let (object, kind, size) = (words.next()?, words.next()?, words.next());
    let Some(size) = size else {
        return Some(None);
    };
    let size: u64 = size.parse().ok()?;
    if kind != "tree" || size > MAX_SIZE {
        return None;
    }
    let mut contents = Vec::new();
    // It ends with a new line.
    answers.take(size + 1).read_to_end(&mut contents).ok()?;
    if contents.len() as u64 != size + 1 {
        return None;
    }
    contents.pop();
    Some(Some(Tree {
        contents,
        hash_length: object.len() / 2,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MustNotBeRead;

    impl Read for MustNotBeRead {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            panic!("this was read");
        }
    }

    /// A folder in a branch may lead to an object of any kind and size.
    #[test]
    fn only_a_folder_of_a_sensible_size_is_read() {
        let too_large = format!("{} tree {}\n", "0".repeat(40), MAX_SIZE + 1);
        let blob = format!("{} blob 100\n", "0".repeat(40));
        for header in [too_large, blob] {
            let mut answers = BufReader::new(header.as_bytes().chain(MustNotBeRead));
            assert!(read_answer(&mut answers).is_none(), "{header}");
        }
        let small = format!("{} tree 2\nab\n", "0".repeat(40));
        let tree = read_answer(&mut small.as_bytes()).unwrap().unwrap();
        assert_eq!(tree.contents, b"ab");
    }
}
