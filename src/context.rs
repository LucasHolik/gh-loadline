//! Finds the records that apply to files or folders, for an agent that is about to
//! change them: those that a file cites, and those with a pattern that matches.

mod report;

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::citations::Citations;
use crate::config::Group;
use crate::patterns::{self, Patterns, Specificity};
use crate::records::{Record, Records};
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
    has_records: bool,
    /// The best first.
    applying: Vec<Applying<'r>>,
    /// How many retired records apply too, unless they are in `applying`.
    retired: Option<usize>,
    /// Records that might apply, but nobody can tell.
    unreadable: Vec<Unreadable<'r>>,
    missing_records: Vec<MissingRecord>,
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
    /// How many files cite it.
    citing_files: usize,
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
    problem: String,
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
    let mut unreadable = Vec::new();
    let mut patterns = Matcher::new(records, |record, problem| {
        if question.all || record.group != Group::Retired {
            unreadable.push(Unreadable {
                file: &record.file,
                id: Some(&record.id),
                problem,
            });
        }
    })?;
    // Whether each file was named, rather than found in a folder or by Git.
    let mut files: BTreeMap<FilePath, bool> = BTreeMap::new();
    let mut named = Vec::new();
    let mut missing_paths = Vec::new();
    let mut gaps = Vec::new();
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
        is_broad |= asked.is_folder || !named.is_empty();
        if !asked.exists {
            missing_paths.push(name.clone());
        }
        named.push(name);
        look_at(repo, &asked, &mut patterns, &mut files, &mut gaps);
    }

    let mut changed = None;
    if question.changed {
        let changes = repo.changed().map_err(|error| error.to_string())?;
        gaps.extend(changes.gaps);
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

    patterns.add_to(&mut found);
    gaps.extend(search(repo, records, &files, &mut found));
    let is_cited = |file: &Unreadable| file.id.is_some_and(|id| found.unusable.contains(id));
    // One that applies anyway needs no guess.
    unreadable.retain(|own| !found.applying.contains_key(own.file));
    unreadable.extend(records.unreadable().iter().map(|own| Unreadable {
        file: &own.file,
        id: own.id.as_deref(),
        problem: own.problem.clone(),
    }));
    unreadable.sort_by_key(|own| (!is_cited(own), own.file));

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
        has_records: !(records.all().is_empty() && records.unreadable().is_empty()),
        applying,
        retired,
        unreadable,
        missing_records: found.missing,
        missing_paths,
        gaps,
    })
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
fn look_at(
    repo: &Repo,
    asked: &Asked,
    patterns: &mut Matcher,
    files: &mut BTreeMap<FilePath, bool>,
    gaps: &mut Vec<String>,
) {
    let real = asked.real.as_ref().unwrap_or(&asked.path);
    let real_path: &Path = real.as_ref();
    // The real path is the same unless there is a symlink.
    let mut places = vec![asked.path.as_ref()];
    places.extend((asked.path != *real).then_some(real_path));

    let mut left_out = 0;
    let mut listed = Vec::new();
    if asked.is_folder {
        listed = files_in(repo.files(), real_path);
        let absent = repo.left_out().iter();
        let absent: Vec<_> = absent
            .filter(|file| file.as_ref().starts_with(real_path))
            .collect();
        left_out = absent.len();
        for file in listed.iter().chain(&absent) {
            let rest = file.as_ref().strip_prefix(real_path);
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
        files.insert(real.clone(), true);
    }
    for file in &listed {
        files.entry((*file).clone()).or_insert(false);
    }

    let nested = repo.nested().iter().filter(|nested| {
        real_path.starts_with(nested) || asked.is_folder && nested.starts_with(real_path)
    });
    let nested: Vec<_> = nested
        .map(|nested| FilePath::from_the_top(nested))
        .collect();
    if !nested.is_empty() {
        gaps.push(format!(
            "What belongs to another Git repository, such as a submodule, is not included: {}.",
            list(&nested, FilePath::to_string)
        ));
    } else if asked.is_folder && asked.exists && listed.is_empty() && left_out == 0 {
        gaps.push(format!(
            "Git lists no files in {}, so none were searched for citations.",
            printable(&name(asked))
        ));
    }
    if left_out > 0 {
        gaps.push(format!(
            "{} in {} that a sparse checkout left out could not be searched for citations.",
            count(left_out, "file"),
            printable(&name(asked))
        ));
    }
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
    /// The IDs that are cited and belong to unreadable records.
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
                citing_files: 0,
                patterns: Vec::new(),
            })
    }

    fn cite(&mut self, record: &'r Record, citing: Citing) {
        let own = self.entry(record);
        own.citing_files += 1;
        let is_direct = citing.replaced.is_none();
        let place = own
            .citations
            .partition_point(|other| !is_direct || other.replaced.is_none());
        own.citations.insert(place, citing);
        own.citations.truncate(MOST_REASONS);
    }
}

/// Searches files for citations. Gives a sentence about those that could not be
/// searched.
fn search<'r>(
    repo: &Repo,
    records: &'r Records,
    files: &BTreeMap<FilePath, bool>,
    found: &mut Found<'r>,
) -> Option<String> {
    if records.prefixes().is_empty() {
        return None;
    }
    let citations = Citations::new(records);
    let unreadable = records.unreadable().iter();
    let unreadable: HashSet<&str> = unreadable.filter_map(|own| own.id.as_deref()).collect();
    // Finding them takes long for one that starts a long chain.
    let mut replacements: HashMap<String, Vec<&'r Record>> = HashMap::new();
    let mut missing = HashSet::new();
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
            if !is_known {
                if unreadable.contains(&*citation.id) {
                    found.unusable.insert(citation.id);
                } else if missing.insert(citation.id.clone()) {
                    found.missing.push(MissingRecord {
                        file: file.clone(),
                        line: citation.line,
                        id: citation.id,
                    });
                }
                continue;
            }
            let newer = replacements
                .entry(citation.id.clone())
                .or_insert_with(|| records.replacements(&citation.id));
            for record in newer.iter() {
                found.cite(record, citing(Some(citation.id.clone())));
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
    /// Calls `invalid` with each record that has a pattern which cannot be used, and
    /// what is wrong with it.
    fn new(
        records: &'r Records,
        mut invalid: impl FnMut(&'r Record, String),
    ) -> Result<Self, String> {
        let mut texts: BTreeMap<&str, Vec<&Record>> = BTreeMap::new();
        for record in records.all() {
            let mut problems = Vec::new();
            for pattern in &record.paths {
                match patterns::check(&pattern.text) {
                    Ok(()) => {
                        let owners = texts.entry(&pattern.text).or_default();
                        if !owners
                            .last()
                            .is_some_and(|last| std::ptr::eq(*last, record))
                        {
                            owners.push(record);
                        }
                    }
                    Err(mistake) => problems.push((pattern, mistake)),
                }
            }
            if let Some((pattern, mistake)) = problems.first() {
                let more = match problems.len() {
                    1 => String::new(),
                    all => format!(" (and {} there)", count(all - 1, "more problem")),
                };
                let problem = format!(
                    "{}:{}: \"{}\" in `paths` {} {}{more}",
                    record.file,
                    pattern.line,
                    excerpt(&pattern.text),
                    printable(mistake.problem),
                    printable(&mistake.next_step),
                );
                invalid(record, problem);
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
        let (prefix, number) = record.id.split_once('-').unwrap_or_default();
        let number = number.trim_start_matches('0');
        (
            record.group,
            self.citations.is_empty(),
            Reverse(self.patterns.first().map(|&(specificity, _)| specificity)),
            // Nothing is less than any date.
            Reverse(record.date.as_deref()),
            Reverse((number.len(), number)),
            prefix,
            &record.file,
        )
    }

    /// How many reasons there are.
    fn reasons(&self) -> usize {
        self.citing_files + self.patterns.len()
    }
}
