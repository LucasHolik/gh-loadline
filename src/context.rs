//! Finds the records that apply to files or folders, for an agent that is about to
//! change them: those that a file cites, and those with a pattern that matches.

mod report;

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::citations::Citations;
use crate::config::{FILE as CONFIG_FILE, Group, IGNORE_KEY};
use crate::layout;
use crate::patterns::{self, Patterns, Specificity};
use crate::records::{Lost, Problem, Record, Records, Successors};
use crate::repo::{Asked, FilePath, ReadError, Repo};
use crate::text::{count, excerpt, list, list_in_words, printable};

/// The most tokens to print, unless the caller says otherwise.
pub const DEFAULT_LIMIT: usize = 4_000;
/// The least that leaves room for the names of a few records, whatever else has to
/// be said.
pub const LOWEST_LIMIT: usize = 500;

/// How many of the reasons why a record applies are given. The rest are counted.
const MOST_REASONS: usize = 2;

/// What somebody wants to change.
pub struct Question {
    /// Files and folders, from the current folder or in full.
    pub paths: Vec<PathBuf>,
    /// Whether to add the files changed on this branch.
    pub changed: bool,
    /// Whether to include retired records.
    pub all: bool,
}

/// Everything that applies, and everything that might. Its text is safe to print,
/// except for what is exact: paths, patterns and titles.
pub struct Context<'r> {
    repo: &'r Repo,
    /// The files and folders that were named. A folder ends with a slash.
    named: Vec<String>,
    changed: Option<Changes>,
    /// Whether the question was about more than one file.
    is_broad: bool,
    /// Whether there may be records that nobody can see, because a sparse checkout left
    /// them out or Git did not list them.
    may_lack_records: bool,
    /// The folders that were searched for records, if there are none in any.
    no_records_in: Option<&'r [String]>,
    /// The best first.
    applying: Vec<Applying<'r>>,
    /// How many retired records apply too, unless they are in `applying`.
    retired: Option<usize>,
    /// Records that might apply, but nobody can tell.
    unreadable: Vec<Unreadable<'r>>,
    missing_records: Vec<MissingRecord>,
    unreplaced: Vec<Unreplaced<'r>>,
    missing_paths: Vec<String>,
    /// What was not looked at, as sentences.
    gaps: Vec<String>,
}

struct Changes {
    paths: Vec<String>,
    compared_with: String,
}

/// A record, and why it applies.
struct Applying<'r> {
    record: &'r Record,
    /// The size of its file, if that is text.
    tokens: Option<usize>,
    /// The first few, with those of the record itself before those of one that it
    /// replaced.
    citations: Vec<Citing>,
    /// How many citations lead to it. A file has one for this record, and one for
    /// each older one that it cites.
    citation_count: usize,
    /// Those that match, the most specific first.
    patterns: Vec<(Specificity, &'r str)>,
}

/// Where a file cites a record.
#[derive(Clone)]
struct Citing {
    file: FilePath,
    line: usize,
    /// The ID in the file, if it is that of a record that this one replaced.
    replaced: Option<String>,
}

struct Unreadable<'r> {
    file: &'r FilePath,
    id: Option<&'r str>,
    problem: Problem,
}

/// A superseded record that a file cites, or that a citation leads to, if nobody can
/// tell what replaced it, or whether that is all.
struct Unreplaced<'r> {
    lost: Lost<'r>,
    /// The first citation.
    citing: Citing,
}

/// An ID without a record, and the first place that has it.
struct MissingRecord {
    id: String,
    file: FilePath,
    line: usize,
}

/// Finds the records that apply. The error is safe to print.
pub fn find<'r>(
    repo: &'r Repo,
    records: &'r Records,
    question: &Question,
) -> Result<Context<'r>, String> {
    let mut found = Found::default();
    let is_wanted = |own: &&Record| question.all || own.group != Group::Retired;
    let unreadable = records.all().iter().filter(is_wanted).filter_map(|own| {
        Some(Unreadable {
            file: &own.file,
            id: Some(&own.id),
            problem: own.problem_in_paths()?,
        })
    });
    let mut unreadable: Vec<_> = unreadable.collect();
    let mut patterns = Matcher::new(records)?;
    // Whether each file was named, rather than found in a folder or by Git.
    let mut files: BTreeMap<FilePath, bool> = BTreeMap::new();
    let mut named = Vec::new();
    let mut missing_paths = Vec::new();
    let mut gaps = Vec::new();
    let mut nested = BTreeSet::new();
    let mut is_broad = question.changed;

    for typed in &question.paths {
        let error = |error| format!("{error}");
        let Some(asked) = repo.find_asked(typed).map_err(error)? else {
            return Err(format!(
                "{} is outside this repository. Give paths of files or folders inside it, from the \
                 current folder or in full.",
                excerpt(&typed.to_string_lossy())
            ));
        };
        let name = name(&asked);
        if named.contains(&name) {
            continue;
        }
        // An alias of Git may have been meant, or not, so nobody should have to guess.
        gaps.extend(asked.passed_over.as_ref().map(|own| {
            let path = &asked.path;
            format!(
                "{own} does not exist, so this is about {path}, from the top of the repository."
            )
        }));
        is_broad |= asked.is_folder || !named.is_empty();
        if !asked.exists {
            missing_paths.push(name.clone());
        }
        named.push(name);
        look_at(
            repo,
            &asked,
            &mut patterns,
            &mut files,
            &mut nested,
            &mut gaps,
        );
    }

    let mut changed = None;
    if question.changed {
        let changes = repo.changed().map_err(|error| error.to_string())?;
        gaps.extend(changes.gaps);
        // Git does not say what changed in these.
        let on_disk = repo.nested().iter().map(PathBuf::as_path);
        nested.extend(on_disk.filter(|own| repo.is_checked_out(own)));
        let left_out: HashSet<_> = repo.left_out().iter().collect();
        let left_out = changes.paths.iter().filter(|own| left_out.contains(own));
        gaps.extend(not_checked_out(left_out.count(), "changed file", ""));
        for path in &changes.paths {
            patterns.match_file(path.as_ref());
            if repo.files().binary_search(path).is_ok() {
                files.entry(path.clone()).or_insert(false);
            } else if repo.nested().iter().any(|own| own == path.as_ref()) {
                patterns.match_folder(path.as_ref());
            }
        }
        changed = Some(Changes {
            paths: changes.paths.iter().map(exact).collect(),
            compared_with: changes.compared_with,
        });
    }

    if !nested.is_empty() {
        let nested: Vec<_> = nested.into_iter().map(FilePath::from_the_top).collect();
        let sentence = format!(
            "What belongs to another Git repository, such as a submodule, is not included: {}.",
            list(&nested, FilePath::to_string)
        );
        gaps.insert(0, sentence);
    }
    patterns.add_to(&mut found);
    gaps.extend(explain_ignored(records, &files));
    gaps.extend(search(repo, records, &files, &mut found));
    let is_cited = |file: &Unreadable| file.id.is_some_and(|id| found.unusable.contains(id));
    // One that applies anyway needs no guess.
    unreadable.retain(|own| !found.applying.contains_key(own.file));
    let doubtful = records.doubtful().iter();
    let doubtful = doubtful.filter(|own| {
        let id = own.id.as_deref();
        id.is_some_and(|id| found.unusable.contains(id))
    });
    unreadable.extend(
        records
            .unreadable()
            .iter()
            .chain(doubtful)
            .map(|own| Unreadable {
                file: &own.file,
                id: own.id.as_deref(),
                problem: own.problem.clone(),
            }),
    );
    unreadable.sort_by_key(|own| (!is_cited(own), own.file));
    // These say the most, so they come first: any record may be missing.
    let left_out = records.explain_left_out().into_iter();
    let unseen: Vec<_> = left_out.chain(layout::explain_git_warnings(repo)).collect();
    let may_lack_records = !unseen.is_empty();
    gaps.splice(0..0, unseen);

    let mut applying: Vec<_> = found.applying.into_values().collect();
    for own in &mut applying {
        own.tokens = records.tokens(&own.record.file);
    }
    let is_current = |own: &Applying| question.all || own.record.group != Group::Retired;
    let all = applying.len();
    applying.retain(is_current);
    let retired = (!question.all).then_some(all - applying.len());
    applying.sort_by(|a, b| a.order().cmp(&b.order()));
    Ok(Context {
        repo,
        named,
        changed,
        is_broad,
        may_lack_records,
        no_records_in: records.searched_in_vain().filter(|_| unreadable.is_empty()),
        applying,
        retired,
        unreadable,
        missing_records: found.missing,
        unreplaced: found.unreplaced,
        missing_paths,
        gaps,
    })
}

/// Finds the open and active records that a question about the whole repository does
/// not lead to: those without `paths`, if no file that Git lists cites them or one that
/// they replaced. Also gives a sentence about files that could not be searched, if any.
pub fn unlinked<'r>(repo: &Repo, records: &'r Records) -> (Vec<&'r Record>, Option<String>) {
    let all = records.all().iter();
    let mut alone: Vec<_> = all
        .filter(|own| own.group != Group::Retired && own.paths.is_empty())
        .collect();
    if alone.is_empty() {
        return (alone, None);
    }
    let files = repo.files().iter().map(|file| (file.clone(), false));
    let mut found = Found::default();
    let gap = search(repo, records, &files.collect(), &mut found);
    alone.retain(|own| !found.applying.contains_key(&own.file));
    (alone, gap)
}

/// The path of what was asked about, as JSON gives it.
fn name(asked: &Asked) -> String {
    let path = exact(&asked.path);
    match (path.is_empty(), asked.is_folder) {
        (true, _) => "./".to_owned(),
        (_, true) => path + "/",
        _ => path,
    }
}

fn exact(path: &FilePath) -> String {
    path.exact().into_owned()
}

/// Matches one path that somebody named with the patterns, and notes which files to
/// search for citations.
fn look_at<'r>(
    repo: &'r Repo,
    asked: &Asked,
    patterns: &mut Matcher,
    files: &mut BTreeMap<FilePath, bool>,
    nested: &mut BTreeSet<&'r Path>,
    gaps: &mut Vec<String>,
) {
    let real = asked.real.as_ref().unwrap_or(&asked.path);
    let real_path: &Path = real.as_ref();
    // The real path is the same unless there is a symlink.
    let mut places = vec![asked.path.as_ref()];
    places.extend((asked.path != *real).then_some(real_path));

    // One file is inside itself.
    let is_inside = |file: &&FilePath| file.as_ref().starts_with(real_path);
    let left_out = repo.left_out().iter().filter(is_inside).count();
    let mut listed = Vec::new();
    if asked.is_folder {
        listed = files_in(repo.files(), real_path);
        // A file that was deleted or left out may be the only one that matches.
        let absent = repo.absent().filter(|file| file.starts_with(real_path));
        for file in listed.iter().map(|file| (*file).as_ref()).chain(absent) {
            let rest = file.strip_prefix(real_path);
            let rest = rest.unwrap_or(Path::new(""));
            for place in &places {
                patterns.match_file(&place.join(rest));
            }
        }
    }
    for place in &places {
        if asked.is_folder {
            patterns.match_folder(place);
        } else {
            patterns.match_file(place);
        }
        if !asked.exists {
            // It may become a folder.
            patterns.match_inside(place);
        }
    }

    if !asked.is_folder && asked.exists {
        files.insert(path_to_search(repo, asked, real), true);
    }
    for file in &listed {
        files.entry((*file).clone()).or_insert(false);
    }

    let others = repo.nested().iter().map(PathBuf::as_path);
    let mut others = others
        .filter(|own| real_path.starts_with(own) || asked.is_folder && own.starts_with(real_path))
        .peekable();
    if others.peek().is_some() {
        nested.extend(others);
    } else if asked.is_folder && asked.exists && listed.is_empty() && left_out == 0 {
        gaps.push(format!(
            "Git lists no files in {}, so none were searched for citations.",
            printable(&name(asked))
        ));
    }
    let place = printable(&name(asked));
    let place = if asked.is_folder {
        format!(" in {place}")
    } else {
        format!(" ({place})")
    };
    gaps.extend(not_checked_out(left_out, "file", &place));
}

/// The path under which to search one file that somebody named, which also decides whether
/// its IDs count: its real one, unless Git lists only the symlink that was named (D-048).
fn path_to_search(repo: &Repo, asked: &Asked, real: &FilePath) -> FilePath {
    let path: &Path = asked.path.as_ref();
    // Git lists a symlink by its real folder, but somebody may have come through another.
    let folder = path.parent().map(|folder| repo.locate_folder(folder));
    let (Some(Ok(Some(folder))), Some(name)) = (folder, path.file_name()) else {
        return real.clone();
    };
    let link = FilePath::from_the_top(&folder.as_ref().join(name));
    if repo.files().binary_search(&link).is_ok() {
        repo.own_path(&link, real).clone()
    } else {
        real.clone()
    }
}

/// A sentence about files whose citations nobody can see, if there are any.
fn not_checked_out(number: usize, unit: &str, place: &str) -> Option<String> {
    (number > 0).then(|| {
        format!(
            "{}{place} that a sparse checkout left out could not be searched for citations.",
            count(number, unit)
        )
    })
}

/// The part of a list of files, which are in order, that is in a folder. Git lists
/// a symlink to a folder as a file, which is not in it.
fn files_in<'f>(files: &'f [FilePath], folder: &Path) -> Vec<&'f FilePath> {
    let start = files.partition_point(|file| file.as_ref() < folder);
    let files = files[start..].iter();
    files
        .take_while(|file| file.as_ref().starts_with(folder))
        .filter(|file| file.as_ref() != folder)
        .collect()
}

/// What is known so far about each record that applies.
#[derive(Default)]
struct Found<'r> {
    /// By the file of the record, because two may have one ID by mistake.
    applying: HashMap<&'r FilePath, Applying<'r>>,
    missing: Vec<MissingRecord>,
    unreplaced: Vec<Unreplaced<'r>>,
    /// The IDs that are cited and belong to files that cannot be used.
    unusable: HashSet<String>,
}

impl<'r> Found<'r> {
    fn entry(&mut self, record: &'r Record) -> &mut Applying<'r> {
        self.applying
            .entry(&record.file)
            .or_insert_with(|| Applying {
                record,
                tokens: None,
                citations: Vec::new(),
                citation_count: 0,
                patterns: Vec::new(),
            })
    }

    fn cite(&mut self, record: &'r Record, citing: Citing) {
        let own = self.entry(record);
        own.citation_count += 1;
        let is_direct = citing.replaced.is_none();
        let place = own
            .citations
            .partition_point(|other| !is_direct || other.replaced.is_none());
        own.citations.insert(place, citing);
        own.citations.truncate(MOST_REASONS);
    }
}

/// A sentence about files that somebody named, but whose IDs are only examples by the
/// config, if there are any.
fn explain_ignored(records: &Records, files: &BTreeMap<FilePath, bool>) -> Option<String> {
    let named = files.iter().filter(|&(_, &is_named)| is_named);
    let named: Vec<_> = named
        .map(|(file, _)| file)
        .filter(|file| records.ignores_ids_in(file))
        .collect();
    (!named.is_empty()).then(|| {
        format!(
            "The IDs in {} were ignored, because `{IGNORE_KEY}` in {CONFIG_FILE} matches {}, so \
             only the `paths` of records could match.",
            list_in_words(&named, |file| file.to_string()),
            if named.len() == 1 { "it" } else { "them" }
        )
    })
}

/// Searches files for citations. Gives a sentence about those that could not be
/// searched.
fn search<'r>(
    repo: &Repo,
    records: &'r Records,
    files: &BTreeMap<FilePath, bool>,
    found: &mut Found<'r>,
) -> Option<String> {
    if records.possible_prefixes().is_empty() {
        return None;
    }
    let citations = Citations::of_doubtful_too(records);
    let unusable = records.unreadable().iter().chain(records.doubtful());
    let unusable: HashSet<&str> = unusable.filter_map(|own| own.id.as_deref()).collect();
    // Finding them takes long for one that starts a long chain.
    let mut successors: HashMap<String, Successors<'r>> = HashMap::new();
    let mut missing = HashSet::new();
    let mut unreplaced = HashSet::new();
    let mut not_searched = Vec::new();
    let mut searched = HashSet::new();
    for (file, &is_named) in files {
        if records.is_set_apart(file) {
            continue;
        }
        let cited = match citations.in_file(repo, file) {
            Ok(cited) => cited,
            Err(ReadError::TooLarge {
                is_binary: true, ..
            }) => continue,
            Err(_) if records.ignores_ids_in(file) => continue,
            Err(error) => {
                // Git lists symlinks to folders and out of the repository as files.
                let is_text = matches!(error, ReadError::Io(_) | ReadError::TooLarge { .. });
                if is_named || is_text {
                    not_searched.push((file, error));
                }
                continue;
            }
        };
        // One text may have several paths, such as CLAUDE.md and AGENTS.md.
        if !cited.is_empty()
            && let Ok(real) = repo.locate(file)
            && (real != *file && files.contains_key(&real) || !searched.insert(real))
        {
            continue;
        }
        for citation in cited {
            let citing = |replaced| Citing {
                file: file.clone(),
                line: citation.line,
                replaced,
            };
            let mut is_known = false;
            for record in records.with_id(&citation.id) {
                found.cite(record, citing(None));
                is_known = true;
            }
            let is_unusable = unusable.contains(&*citation.id);
            if is_unusable {
                found.unusable.insert(citation.id.clone());
            }
            if !is_known {
                if !is_unusable && missing.insert(citation.id.clone()) {
                    found.missing.push(MissingRecord {
                        file: file.clone(),
                        line: citation.line,
                        id: citation.id,
                    });
                }
                continue;
            }
            let newer = successors
                .entry(citation.id.clone())
                .or_insert_with(|| records.successors(&citation.id));
            for record in &newer.known {
                found.cite(record, citing(Some(citation.id.clone())));
            }
            for lost in &newer.unknown {
                if unreplaced.insert(&*lost.record.id) {
                    let is_other = lost.record.id != citation.id;
                    found.unreplaced.push(Unreplaced {
                        lost: lost.clone(),
                        citing: citing(is_other.then(|| citation.id.clone())),
                    });
                }
            }
        }
    }
    let start = match &not_searched[..] {
        [] => return None,
        [(file, error)] => {
            let (reason, _) = error.explain();
            return Some(format!(
                "{file} was not searched for citations, because {reason}."
            ));
        }
        files => count(files.len(), "file"),
    };
    Some(format!(
        "{start} were not searched for citations, because they are over 10 MiB or cannot be read: \
         {}.",
        list_in_words(&not_searched, |(file, _)| file.to_string())
    ))
}

/// The patterns of all records, and which of them have matched.
struct Matcher<'r> {
    /// Each pattern once, with the records that have it.
    texts: Vec<(&'r str, Vec<&'r Record>)>,
    patterns: Patterns,
    /// For each of `patterns`, its position in `texts`. A path has two, because it
    /// may be that of a folder.
    positions: Vec<usize>,
    /// How specific each of `texts` was where it matched, if it did.
    matched: Vec<Option<Specificity>>,
}

/// Stands for any new file in a folder. No pattern can have this character.
const ANY_NAME: &str = "\0";

impl<'r> Matcher<'r> {
    /// Takes every pattern that is valid.
    fn new(records: &'r Records) -> Result<Self, String> {
        let mut texts: BTreeMap<&str, Vec<&Record>> = BTreeMap::new();
        for record in records.all() {
            let all = record.paths.iter().map(|own| &*own.text);
            for pattern in all.filter(|own| patterns::check(own).is_ok()) {
                let owners = texts.entry(pattern).or_default();
                if !owners
                    .last()
                    .is_some_and(|last| std::ptr::eq(*last, record))
                {
                    owners.push(record);
                }
            }
        }
        let texts: Vec<_> = texts.into_iter().collect();
        let mut positions = Vec::new();
        let mut all = Vec::new();
        for (position, (text, _)) in texts.iter().enumerate() {
            positions.push(position);
            all.push((*text).to_owned());
            if !patterns::is_glob(text) {
                positions.push(position);
                all.push(format!("{text}/**"));
            }
        }
        let patterns = Patterns::new(all.iter().map(String::as_str))
            .map_err(|problem| format!("the patterns in `paths` cannot be used: {problem}."))?;
        Ok(Self {
            matched: vec![None; texts.len()],
            texts,
            patterns,
            positions,
        })
    }

    fn match_file(&mut self, path: &Path) {
        self.keep(self.patterns.matching(path));
    }

    /// Finds the patterns that match any new file in a folder, or only something in
    /// it. Those of the files that it has are separate.
    fn match_folder(&mut self, folder: &Path) {
        self.match_file(&folder.join(ANY_NAME));
        self.match_inside(folder);
    }

    fn match_inside(&mut self, folder: &Path) {
        self.keep(self.patterns.inside(folder));
    }

    fn keep(&mut self, found: Vec<(usize, Specificity)>) {
        for (position, specificity) in found {
            let best = &mut self.matched[self.positions[position]];
            *best = (*best).max(Some(specificity));
        }
    }

    fn add_to(self, found: &mut Found<'r>) {
        let matched = self.texts.into_iter().zip(self.matched);
        for ((text, owners), specificity) in matched {
            let Some(specificity) = specificity else {
                continue;
            };
            for record in owners {
                found.entry(record).patterns.push((specificity, text));
            }
        }
        for own in found.applying.values_mut() {
            // This keeps the order of equal ones.
            own.patterns
                .sort_by_key(|&(specificity, _)| Reverse(specificity));
        }
    }
}

impl Applying<'_> {
    /// What decides its place, from the most important to the last resort. The least
    /// comes first.
    fn order(&self) -> impl Ord {
        let record = self.record;
        (
            record.group,
            self.citations.is_empty(),
            Reverse(self.patterns.first().map(|&(specificity, _)| specificity)),
            // Nothing is less than any date.
            Reverse(record.date.as_deref()),
            Reverse(record.number()),
            // Now this compares the prefixes.
            &record.id,
            &record.file,
        )
    }

    /// How many reasons there are.
    fn reasons(&self) -> usize {
        self.citation_count + self.patterns.len()
    }
}
