//! Finds, reads and validates the records of a repository: decisions, bugs, edge
//! cases and any other type, one Markdown file each (D-027).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;

use crate::config::{self, Config, Group, Limit, RecordType};
use crate::findings::{Finding, Kind};
use crate::frontmatter::{self, Document, Field, Mistake, Node, Text, Value};
use crate::patterns;
use crate::repo::{FilePath, ReadError, Repo};
use crate::text::{count, excerpt, list_at_most, list_in_words, nearest, printable};
use crate::tokens;

/// The status of a record that another one replaces.
pub const SUPERSEDED: &str = "superseded";
const REQUIRED: [&str; 3] = ["id", "title", "status"];
const OPTIONAL: [&str; 3] = ["date", "paths", "supersedes"];
/// The fewest digits in an ID.
pub const FEWEST_DIGITS: usize = 3;
/// The most statuses that a message lists. The built-in types have fewer.
const MOST_STATUSES: usize = 10;
/// The most files that are kept as those that may supersede one record.
const MOST_CLAIMS: usize = 3;
/// The most records that are named as those that supersede one with such a file.
const MOST_KNOWN: usize = 3;

/// Every record of a repository. The text after the frontmatter is not kept,
/// because thousands of records could fill the memory with it.
pub struct Records {
    records: Vec<Record>,
    unreadable: Vec<Unreadable>,
    /// Files with an ID in their names that may not be records.
    doubtful: Vec<Unreadable>,
    /// How many files that may be records a sparse checkout left out, and the
    /// folders of their types.
    left_out: (usize, Vec<String>),
    /// The folder of every type.
    folders: Vec<String>,
    /// The positions in `records` of those with each ID.
    by_id: HashMap<String, Vec<usize>>,
    ids: Ids,
    /// The tokens in every file that is held to the limit for records. Nothing
    /// for one that cannot be read, or is binary, because the check has a rule of
    /// its own for those.
    sizes: HashMap<FilePath, Option<Size>>,
    /// The limit in tokens, if records are checked.
    limit: Option<usize>,
    findings: Vec<Finding>,
}

/// The tokens in the file of a record.
#[derive(Clone, Copy)]
struct Size {
    all: usize,
    /// Those before the text. 0 if the frontmatter never ends, because then nobody
    /// can tell where the text starts.
    frontmatter: usize,
}

/// What citations need to know about IDs.
struct Ids {
    /// Every ID that a file has in its name or in its `id` field.
    known: HashSet<String>,
    /// The IDs of each file that is a record, readable or not.
    of_files: HashMap<FilePath, Vec<String>>,
    /// The prefixes that records have.
    prefixes: HashSet<String>,
    /// These, and those of files that may not be records.
    possible_prefixes: HashSet<String>,
    /// Files in the folders of types that are never records, such as templates.
    set_apart: HashSet<FilePath>,
    /// For each superseded record, the positions of those that supersede it, and
    /// nothing for any other. Records that share an ID count as the first of them.
    replaced_by: Vec<Option<Vec<usize>>>,
    /// By the IDs of superseded records, for those that a file may supersede which
    /// has a mistake that hides it.
    clues: HashMap<String, Clues>,
    /// The position of the first record with each ID.
    first: HashMap<String, usize>,
}

/// A record whose ID, title, status and paths are known. Something else about it
/// may still be wrong.
pub struct Record {
    pub id: String,
    pub title: String,
    pub status: String,
    pub group: Group,
    /// As `YYYY-MM-DD`, so later ones compare as greater.
    pub date: Option<String>,
    /// Patterns for the files that it applies to, as they were written.
    pub paths: Vec<Text>,
    /// The IDs of the records that it replaces.
    pub supersedes: Vec<String>,
    pub file: FilePath,
    /// The position of its type in those of the config.
    pub record_type: usize,
    status_line: usize,
    supersedes_line: usize,
}

/// A file that is a record, but not a readable one.
#[derive(Clone)]
pub struct Unreadable {
    pub file: FilePath,
    /// From the `id` field, or else the name of the file.
    pub id: Option<String>,
    pub problem: Problem,
}

/// What is wrong with a file, whether or not records are checked. Safe to print.
#[derive(Clone, Debug, Default)]
pub struct Problem {
    /// Names the file, and makes sense alone.
    pub message: String,
    pub next_step: String,
    pub line: Option<usize>,
    /// How many more problems the file has.
    pub more: usize,
}

/// What took the place of a superseded record.
pub struct Successors<'r> {
    /// The records at the end of each chain, which are not superseded themselves.
    pub known: Vec<&'r Record>,
    /// Where the trail is lost, perhaps already at the first record.
    pub unknown: Vec<Lost<'r>>,
}

/// A superseded record of which nobody can tell what replaced it, or whether that is
/// all.
///
/// It is small, because where thousands of records supersede each other, each of them
/// may lead to all the others.
#[derive(Clone)]
pub struct Lost<'r> {
    pub record: &'r Record,
    pub clues: &'r Clues,
}

/// What can be said about the replacement of a record that is not known. All of it
/// may be empty.
pub struct Clues {
    /// Up to three files that may supersede it, but have a mistake in their
    /// frontmatter that hides it.
    pub perhaps_by: Vec<FilePath>,
    /// The IDs of up to three other records that supersede it for certain, and lead to
    /// one that is not superseded.
    pub also_by: Vec<String>,
    /// How many more there are of these.
    pub more: usize,
}

static NO_CLUES: Clues = Clues {
    perhaps_by: Vec::new(),
    also_by: Vec::new(),
    more: 0,
};

/// The types, with quick ways to find one.
struct Types<'a> {
    all: &'a [RecordType],
    by_prefix: HashMap<&'a str, usize>,
    by_folder: HashMap<&'a Path, usize>,
}

/// What one file says about IDs, whether or not the rest of it can be read.
struct Source {
    file: FilePath,
    /// From the `id` field, with its line.
    id: Option<(String, usize)>,
    name_id: Option<String>,
    record: Option<Record>,
}

impl Records {
    /// Finds and reads every record. Mistakes are kept as findings, but only if
    /// the config asks for records to be checked.
    pub fn load(repo: &Repo, config: &Config) -> Self {
        let types = Types::new(config.record_types());
        let limit = config.record_limit();
        let is_checked = limit.is_some();
        let mut findings = Vec::new();
        let mut sizes = HashMap::new();
        let mut unreadable = Vec::new();
        let mut doubtful = Vec::new();
        let mut sources = Vec::new();
        let mut problems = HashMap::new();
        let mut claimed = HashMap::new();
        for (path, folder_type) in candidates(repo, &types) {
            let name_id = types.id_at_start(&file_name(path)).map(str::to_owned);
            let contents = match repo.read(path) {
                Ok(contents) => contents,
                // A link to a folder, or a file deleted a moment ago.
                Err(ReadError::Missing | ReadError::Folder) => continue,
                Err(error) => {
                    if name_id.is_some() {
                        // The check reports it when it tries to measure it.
                        sizes.insert(path.clone(), None);
                        unreadable.push(Unreadable {
                            file: path.clone(),
                            id: name_id,
                            problem: Problem::cannot_be_read(path, &error),
                        });
                    }
                    continue;
                }
            };
            let known = findings.len();
            let reader = Reader {
                path,
                types: &types,
                folder_type,
                name_id,
                findings: &mut findings,
                claimed: &mut claimed,
            };
            let is_binary = tokens::is_binary(&contents);
            match reader.read(contents) {
                Found::Record(source, size) => {
                    sizes.insert(path.clone(), (!is_binary).then_some(size));
                    if source.record.is_none() {
                        problems.insert(path, first_problem(&findings[known..]));
                    }
                    sources.push(*source);
                }
                Found::NoFrontmatter { id, is_conflict } => {
                    let own = Unreadable {
                        file: path.clone(),
                        id: Some(id),
                        problem: first_problem(&findings[known..]),
                    };
                    // Without the table, this is an ordinary file. But nobody means
                    // to keep a conflict, and it hides the frontmatter.
                    if is_checked || is_conflict {
                        unreadable.push(own);
                    } else {
                        doubtful.push(own);
                    }
                }
                Found::Other => {}
            }
        }

        if is_checked {
            findings.extend(repeated_ids(&sources));
            let known_only_by_file: Vec<_> = unreadable
                .iter()
                .filter_map(|file| file.id.as_deref())
                .collect();
            findings.extend(check_supersedes(
                &types,
                &sources,
                &claimed,
                &known_only_by_file,
            ));
        } else {
            findings.clear();
            findings.extend(not_checked(&types, &sources, config.has_file()));
        }

        let mut records = Vec::new();
        let mut by_id: HashMap<String, Vec<usize>> = HashMap::new();
        for source in sources {
            if let Some(record) = source.record {
                by_id
                    .entry(record.id.clone())
                    .or_default()
                    .push(records.len());
                records.push(record);
            } else {
                unreadable.push(Unreadable {
                    problem: problems.remove(&source.file).unwrap_or_default(),
                    file: source.file,
                    id: source.id.map(|(id, _)| id).or(source.name_id),
                });
            }
        }
        unreadable.sort_by(|a, b| a.file.cmp(&b.file));
        let left_out = add_left_out(repo, &types, &mut doubtful);
        let folders = types.all.iter().map(|own| own.folder.clone());
        Self {
            ids: Ids::new(repo, &types, &records, &unreadable, &doubtful, &claimed),
            records,
            unreadable,
            doubtful,
            left_out,
            folders: folders.collect(),
            by_id,
            sizes,
            limit,
            findings,
        }
    }

    /// Every record that can be used, in the order of their files.
    pub fn all(&self) -> &[Record] {
        &self.records
    }

    /// The records with this ID: one, unless two files share it by mistake.
    pub fn with_id(&self, id: &str) -> impl Iterator<Item = &Record> {
        let positions = self.by_id.get(id).map_or(&[][..], Vec::as_slice);
        positions.iter().map(|&position| &self.records[position])
    }

    /// The records that `all` leaves out, because they cannot be read or lack
    /// what every record needs. Name them wherever records are left out.
    pub fn unreadable(&self) -> &[Unreadable] {
        &self.unreadable
    }

    /// Files whose names start with an ID, but of which nobody can say whether they
    /// are records: one without frontmatter, unless records are checked, and one
    /// that a sparse checkout left out. Name one only if somebody means its ID,
    /// because the first may be in the format of another tool (D-027).
    pub fn doubtful(&self) -> &[Unreadable] {
        &self.doubtful
    }

    /// A sentence about files that may be records, but that a sparse checkout left
    /// out. Show it wherever a record could be missed. Safe to print.
    pub fn explain_left_out(&self) -> Option<String> {
        let (number, folders) = &self.left_out;
        let them = if *number == 1 { "it" } else { "them" };
        (*number > 0).then(|| {
            format!(
                "A sparse checkout left out {} in {} that may be {}. {GET_LEFT_OUT} {them}.",
                count(*number, "file"),
                list_in_words(folders, |folder| excerpt(folder)),
                if *number == 1 { "a record" } else { "records" },
            )
        })
    }

    /// The folders where records were looked for, if there are none at all.
    pub fn searched_in_vain(&self) -> Option<&[String]> {
        let is_empty = self.records.is_empty() && self.unreadable.is_empty();
        (is_empty && self.left_out.0 == 0).then_some(&*self.folders)
    }

    /// Whether a file has this ID, even if it is not a record that can be read.
    pub fn exists(&self, id: &str) -> bool {
        self.ids.known.contains(id)
    }

    /// Whether a file is next to records but left alone, because its name starts
    /// with `_`. What a template mentions is only an example.
    pub fn is_set_apart(&self, path: &FilePath) -> bool {
        self.ids.set_apart.contains(path)
    }

    /// The prefixes that at least one record has.
    pub fn prefixes(&self) -> &HashSet<String> {
        &self.ids.prefixes
    }

    /// These, and the prefixes of the files in `doubtful`.
    pub fn possible_prefixes(&self) -> &HashSet<String> {
        &self.ids.possible_prefixes
    }

    /// The IDs of a file that is a record, readable or not, or is in `doubtful`.
    /// There are two if its name and its `id` differ, and none if neither can be
    /// read.
    pub fn ids_in(&self, path: &FilePath) -> Option<&[String]> {
        self.ids.of_files.get(path).map(Vec::as_slice)
    }

    /// What took the place of a superseded record, however many steps away, and where
    /// a mistake in the records hides it. Both are empty if the record is not
    /// superseded, or shares its ID with one that is not.
    pub fn successors(&self, id: &str) -> Successors<'_> {
        let mut known = Vec::new();
        let mut unknown = Vec::new();
        let start = self.ids.first.get(id).copied();
        let mut seen = vec![false; self.records.len()];
        let mut next = Vec::from_iter(start);
        while let Some(position) = next.pop() {
            seen[position] = true;
            match &self.ids.replaced_by[position] {
                Some(newer) => {
                    let id = &self.records[position].id;
                    if newer.is_empty() || self.ids.clues.contains_key(id) {
                        unknown.push(position);
                    }
                    let mut is_new = |own: usize| !std::mem::replace(&mut seen[own], true);
                    next.extend(newer.iter().filter(|&&own| is_new(own)));
                }
                None if Some(position) != start => known.push(position),
                None => {}
            }
        }
        // Records that supersede each other in a loop lead nowhere.
        let is_lost = |start: &usize| self.ids.replaced_by[*start].is_some();
        if known.is_empty() && unknown.is_empty() {
            unknown.extend(start.filter(is_lost));
        }
        known.sort_unstable();
        unknown.sort_unstable();
        let unknown = unknown.into_iter().map(|position| {
            let record = &self.records[position];
            let clues = self.ids.clues.get(&record.id).unwrap_or(&NO_CLUES);
            Lost { record, clues }
        });
        Successors {
            unknown: unknown.collect(),
            known: known.into_iter().map(|own| &self.records[own]).collect(),
        }
    }

    /// What is wrong with the records, or a note that they are not checked. Those
    /// that are too long, or whose files cannot be read, are not here, because
    /// that goes for every file with a limit.
    pub fn findings(&self) -> &[Finding] {
        &self.findings
    }

    /// The limit for a file if it is a record and records are checked. Any limit
    /// from the config comes first.
    pub fn limit_for(&self, path: &FilePath) -> Option<Limit> {
        let tokens = self.limit.filter(|_| self.sizes.contains_key(path))?;
        Some(Limit {
            tokens,
            is_exact: true,
        })
    }

    /// Whether a file is held to the limit for records, or would be if records were
    /// checked.
    pub fn is_measured(&self, path: &FilePath) -> bool {
        self.sizes.contains_key(path)
    }

    /// The tokens in the file of a record, which need not be read again. Nothing
    /// for any other file, and for a binary one.
    pub fn tokens(&self, path: &FilePath) -> Option<usize> {
        Some(self.sizes.get(path)?.as_ref()?.all)
    }

    /// How many of those are in its frontmatter: 0 for any other file, for a binary
    /// one, and if the frontmatter never ends.
    pub fn frontmatter_tokens(&self, path: &FilePath) -> usize {
        let size = self.sizes.get(path).copied().flatten();
        size.map_or(0, |size| size.frontmatter)
    }
}

impl Record {
    /// Reads everything after the frontmatter. Bytes that are not valid UTF-8 are
    /// replaced.
    pub fn body(&self, repo: &Repo) -> Result<String, ReadError> {
        let contents = repo.read(&self.file)?;
        let text = String::from_utf8_lossy(&contents);
        // If someone has just removed the frontmatter, all of it is the body.
        let body = frontmatter::split(&text).map_or(&*text, |document| document.body());
        Ok(body.to_owned())
    }

    /// The number in its ID, to compare with others. It may have any number of digits.
    pub fn number(&self) -> impl Ord + use<'_> {
        let (_, number) = self.id.split_once('-').unwrap_or_default();
        let number = number.trim_start_matches('0');
        (number.len(), number)
    }

    /// What is wrong with its patterns, if any of them is not valid. Nobody can tell
    /// what such a record applies to.
    pub fn problem_in_paths(&self) -> Option<Problem> {
        let all = self.paths.iter();
        let mut wrong = all.filter_map(|own| Some((own, patterns::check(&own.text).err()?)));
        let (pattern, mistake) = wrong.next()?;
        Some(Problem {
            message: format!(
                "{}:{}: \"{}\" in `paths` {}",
                self.file,
                pattern.line,
                excerpt(&pattern.text),
                printable(mistake.problem),
            ),
            next_step: printable(&mistake.next_step),
            line: Some(pattern.line),
            more: wrong.count(),
        })
    }

    /// Whether another record takes its place, by its status.
    pub fn is_superseded(&self) -> bool {
        self.status == SUPERSEDED
    }
}

impl Source {
    /// The IDs in the file and in its name.
    fn ids(&self) -> impl Iterator<Item = &str> {
        let field = self.id.as_ref().map(|(id, _)| id.as_str());
        field.into_iter().chain(self.name_id.as_deref())
    }

    fn id(&self) -> Option<&str> {
        self.ids().next()
    }

    /// Whether the name starts with another ID than that of the file, so that
    /// nobody can tell which is right.
    fn has_two_ids(&self) -> bool {
        self.ids().any(|id| self.id() != Some(id))
    }
}

impl<'a> Types<'a> {
    fn new(all: &'a [RecordType]) -> Self {
        let positions = || all.iter().enumerate();
        Self {
            all,
            by_prefix: positions().map(|(at, own)| (&*own.prefix, at)).collect(),
            by_folder: positions()
                .map(|(at, own)| (Path::new(&own.folder), at))
                .collect(),
        }
    }

    /// The type of the deepest folder that holds a file.
    fn of_folder(&self, path: &FilePath) -> Option<usize> {
        let mut folders = path.as_ref().ancestors().skip(1);
        folders.find_map(|folder| self.by_folder.get(folder).copied())
    }

    /// The type that an ID belongs to, or nothing if the text is not an ID: a
    /// prefix, a hyphen and three or more digits.
    fn of_id(&self, text: &str) -> Option<usize> {
        let (prefix, number) = text.split_once('-')?;
        let is_number =
            number.len() >= FEWEST_DIGITS && number.bytes().all(|byte| byte.is_ascii_digit());
        self.by_prefix.get(prefix).copied().filter(|_| is_number)
    }

    /// The ID that a file name starts with, as a whole word.
    fn id_at_start<'t>(&self, name: &'t str) -> Option<&'t str> {
        let (prefix, rest) = name.split_once('-')?;
        let end = rest.find(|next: char| !next.is_alphanumeric());
        let id = &name[..prefix.len() + 1 + end.unwrap_or(rest.len())];
        self.of_id(id).map(|_| id)
    }

    /// Whether the YAML has a line `id:` with a value that starts like an ID. This
    /// goes by the text, so that a mistake elsewhere cannot hide a record.
    fn has_id_line(&self, yaml: &str) -> bool {
        yaml.lines().any(|line| self.starts_like_id(id_line(line)))
    }

    fn starts_like_id(&self, value: Option<&str>) -> bool {
        let prefix = value.and_then(|value| value.split_once('-'));
        prefix.is_some_and(|(prefix, _)| self.by_prefix.contains_key(prefix))
    }

    /// Every ID in a text, as whole words.
    fn ids_in<'t>(&self, text: &'t str) -> impl Iterator<Item = &'t str> {
        text.split(|letter: char| !letter.is_alphanumeric() && letter != '-')
            .filter(|word| self.of_id(word).is_some())
    }
}

/// The value in a line `id: value`, without any quotes.
fn id_line(line: &str) -> Option<&str> {
    let quotes = ['"', '\''];
    let (name, value) = line.split_once(':')?;
    let is_id = !name.starts_with(char::is_whitespace) && name.trim().trim_matches(quotes) == "id";
    is_id.then(|| value.trim().trim_matches(quotes))
}

fn file_name(path: &FilePath) -> String {
    let name = path.as_ref().file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// How to get files that a sparse checkout left out. It ends before "it" or "them".
const GET_LEFT_OUT: &str = "`git sparse-checkout add <folder>` gets";

/// Counts the files that a sparse checkout left out and that may be records, and
/// gives the folders of their types. Those with an ID in their names are doubtful.
fn add_left_out(
    repo: &Repo,
    types: &Types,
    doubtful: &mut Vec<Unreadable>,
) -> (usize, Vec<String>) {
    let mut number = 0;
    let mut folders = BTreeSet::new();
    let files = repo.left_out().iter().filter(|path| may_be_record(path));
    for path in files {
        let Some(folder_type) = types.of_folder(path) else {
            continue;
        };
        number += 1;
        folders.insert(types.all[folder_type].folder.clone());
        doubtful.extend(types.id_at_start(&file_name(path)).map(|id| Unreadable {
            file: path.clone(),
            id: Some(id.to_owned()),
            problem: Problem {
                message: format!("{path} was left out by a sparse checkout."),
                next_step: format!("{GET_LEFT_OUT} it."),
                ..Problem::default()
            },
        }));
    }
    (number, folders.into_iter().collect())
}

/// Whether a file in the folder of a type is not known to be something else.
fn may_be_record(path: &FilePath) -> bool {
    path.is_markdown() && !file_name(path).starts_with('_')
}

/// The files that may be records, with the type of their folder. Where several
/// paths lead to one file, only one is given: the file's own, if it is listed.
fn candidates<'a>(repo: &'a Repo, types: &Types) -> Vec<(&'a FilePath, usize)> {
    let mut files: Vec<_> = repo
        .files()
        .iter()
        .filter(|path| may_be_record(path))
        .filter_map(|path| Some((path, types.of_folder(path)?)))
        .map(|(path, folder_type)| (path, folder_type, repo.locate(path).ok()))
        .collect();
    files.sort_by_key(|(path, _, real)| real.as_ref() != Some(*path));
    let mut known = HashSet::new();
    files.retain(|(_, _, real)| real.clone().is_none_or(|real| known.insert(real)));
    files.sort_by_key(|&(path, ..)| path);
    files
        .into_iter()
        .map(|(path, folder_type, _)| (path, folder_type))
        .collect()
}

impl Ids {
    fn new(
        repo: &Repo,
        types: &Types,
        records: &[Record],
        unreadable: &[Unreadable],
        doubtful: &[Unreadable],
        claimed: &Claimed,
    ) -> Self {
        let mut known = HashSet::new();
        let mut set_apart = HashSet::new();
        for path in repo.files().iter().chain(repo.left_out()) {
            let name = file_name(path);
            let id = types.id_at_start(&name);
            let is_set_apart = path.is_markdown() && name.starts_with('_');
            if (id.is_some() || is_set_apart) && types.of_folder(path).is_some() {
                known.extend(id.map(str::to_owned));
                set_apart.extend(is_set_apart.then(|| path.clone()));
            }
        }

        let mut of_files = HashMap::new();
        let mut prefixes = HashSet::new();
        let readable = records.iter().map(|own| (&own.file, Some(&own.id)));
        let others = unreadable.iter().map(|own| (&own.file, own.id.as_ref()));
        for (file, id) in readable.chain(others) {
            let name = file_name(file);
            let name_id = types.id_at_start(&name).map(str::to_owned);
            let ids: Vec<_> = id.cloned().into_iter().chain(name_id).collect();
            let mut own = ids.iter().filter_map(|id| Some(id.split_once('-')?.0));
            // If the two are of different types, one is a mistake.
            if let Some(prefix) = own.next().filter(|first| own.all(|other| other == *first)) {
                prefixes.insert(prefix.to_owned());
            }
            known.extend(ids.iter().cloned());
            of_files.insert(file.clone(), ids);
        }
        let mut possible_prefixes = prefixes.clone();
        for own in doubtful {
            let ids = Vec::from_iter(own.id.clone());
            let prefix = ids.first().and_then(|id| Some(id.split_once('-')?.0));
            possible_prefixes.extend(prefix.map(str::to_owned));
            of_files.insert(own.file.clone(), ids);
        }

        let mut first = HashMap::new();
        for (position, record) in records.iter().enumerate() {
            first.entry(record.id.clone()).or_insert(position);
        }
        let mut replaced_by = vec![None; records.len()];
        for &position in first.values() {
            replaced_by[position] = Some(Vec::new());
        }
        for record in records.iter().filter(|own| own.status != SUPERSEDED) {
            replaced_by[first[&record.id]] = None;
        }
        for record in records {
            for old in &record.supersedes {
                let old = first.get(old).and_then(|&old| replaced_by[old].as_mut());
                if let Some(newer) = old {
                    newer.push(first[&record.id]);
                }
            }
        }
        let leads_on = lead_on(&replaced_by);
        let mut clues = HashMap::new();
        for record in records.iter().filter(|own| own.status == SUPERSEDED) {
            let files = claimed.get(&record.id).into_iter().flatten();
            let files = files.filter(|&&file| *file != record.file);
            let files = files.take(MOST_CLAIMS);
            let files: Vec<FilePath> = files.map(|&file| file.clone()).collect();
            if files.is_empty() {
                continue;
            }
            let position = first[&record.id];
            let newer = replaced_by[position].iter().flatten().copied();
            // One that supersedes itself says nothing.
            let newer = newer.filter(|&own| own != position && leads_on[own]);
            let newer = Vec::from_iter(newer.collect::<BTreeSet<_>>());
            let named = newer.iter().take(MOST_KNOWN);
            let own = Clues {
                perhaps_by: files,
                also_by: named.map(|&own| records[own].id.clone()).collect(),
                more: newer.len().saturating_sub(MOST_KNOWN),
            };
            clues.insert(record.id.clone(), own);
        }
        Self {
            known,
            of_files,
            prefixes,
            possible_prefixes,
            clues,
            set_apart,
            replaced_by,
            first,
        }
    }
}

/// Whether each record is not superseded, or leads to one that is not, however many
/// steps away. For each superseded one, this takes the positions of those that
/// supersede it.
fn lead_on(replaced_by: &[Option<Vec<usize>>]) -> Vec<bool> {
    let mut older = vec![Vec::new(); replaced_by.len()];
    for (old, newer) in replaced_by.iter().enumerate() {
        for &newer in newer.iter().flatten() {
            older[newer].push(old);
        }
    }
    let mut leads: Vec<_> = replaced_by.iter().map(Option::is_none).collect();
    let mut next: Vec<_> = (0..leads.len()).filter(|&own| leads[own]).collect();
    while let Some(position) = next.pop() {
        for &old in &older[position] {
            if !std::mem::replace(&mut leads[old], true) {
                next.push(old);
            }
        }
    }
    leads
}

/// What a file in the folder of a type turned out to be.
enum Found {
    /// A record, readable or not, with its size.
    Record(Box<Source>, Size),
    /// Only its name, which starts with this ID, says that it is one.
    NoFrontmatter {
        id: String,
        /// Whether it starts with a merge conflict instead.
        is_conflict: bool,
    },
    Other,
}

/// Every ID that some record supersedes, or may do. If `supersedes` cannot be read,
/// that is each one in the frontmatter, so that one mistake is not reported twice.
/// Each has the first few files that a mistake keeps from replacing it.
type Claimed<'r> = HashMap<String, Vec<&'r FilePath>>;

/// Reads one file, and adds what is wrong with it to the findings.
struct Reader<'a, 'r> {
    path: &'r FilePath,
    types: &'a Types<'a>,
    /// The type whose folder has the file.
    folder_type: usize,
    name_id: Option<String>,
    findings: &'a mut Vec<Finding>,
    claimed: &'a mut Claimed<'r>,
}

impl Reader<'_, '_> {
    fn read(mut self, contents: Vec<u8>) -> Found {
        let (text, first_invalid) = match String::from_utf8(contents) {
            Ok(text) => (text, None),
            Err(error) => (
                String::from_utf8_lossy(error.as_bytes()).into_owned(),
                Some(error.utf8_error().valid_up_to()),
            ),
        };
        let Some(document) = frontmatter::split(&text) else {
            let Some(id) = self.name_id.clone() else {
                return Found::Other;
            };
            let is_conflict = frontmatter::is_conflict(text.lines().next().unwrap_or_default());
            self.explain_no_frontmatter(&text, &id, first_invalid);
            return Found::NoFrontmatter { id, is_conflict };
        };
        if self.name_id.is_none() && !self.types.has_id_line(document.yaml()) {
            return Found::Other;
        }

        let body_start = text.len() - document.body().len();
        // The text is the same up to the first invalid byte. In the body, that is
        // no worse than in any other document.
        let fields = match first_invalid.filter(|&position| position < body_start) {
            Some(position) => Err(not_utf8(&text, position)),
            None => document.fields(),
        };
        let all = tokens::estimate(text.as_bytes());
        let has_end = document.body_start().is_some();
        let size = Size {
            all,
            frontmatter: if has_end {
                all - tokens::estimate(document.body().as_bytes())
            } else {
                0
            },
        };
        let mut source = Source {
            file: self.path.clone(),
            id: None,
            name_id: self.name_id.clone(),
            record: None,
        };
        match fields {
            Ok(fields) => self.read_fields(&fields, &document, &mut source),
            Err(mistake) => {
                self.add_mistake(Kind::RecordInvalidFrontmatter, mistake);
                self.claim_all(&document);
                if source.name_id.is_none() {
                    let mut ids = document.yaml().lines().filter_map(id_line);
                    let id = ids.find(|id| self.types.of_id(id).is_some());
                    source.name_id = id.map(str::to_owned);
                }
            }
        }
        Found::Record(Box::new(source), size)
    }

    /// Takes every ID in the frontmatter for one that the record may supersede.
    fn claim_all(&mut self, document: &Document) {
        for id in self.types.ids_in(document.yaml()) {
            self.claim(id, true);
        }
    }

    /// Notes that this file supersedes a record, and whether a mistake keeps it from
    /// being used as the replacement.
    fn claim(&mut self, id: &str, is_hidden: bool) {
        if !self.claimed.contains_key(id) {
            self.claimed.insert(id.to_owned(), Vec::new());
        }
        if let Some(files) = self.claimed.get_mut(id)
            && is_hidden
            // One more, because the frontmatter also has the file's own ID.
            && files.len() <= MOST_CLAIMS
            && files.last() != Some(&self.path)
        {
            files.push(self.path);
        }
    }

    fn explain_no_frontmatter(&mut self, text: &str, id: &str, first_invalid: Option<usize>) {
        let first = text.lines().next().unwrap_or_default();
        if frontmatter::is_conflict(first) {
            let mistake = Mistake {
                line: 1,
                problem: "a merge conflict starts here, so the frontmatter cannot be read."
                    .to_owned(),
                next_step: "Keep the right version, and remove the lines that start with \
                            `<<<<<<<`, `=======` and `>>>>>>>`."
                    .to_owned(),
            };
            return self.add_mistake(Kind::RecordInvalidFrontmatter, mistake);
        }
        // Such as UTF-16, where this would look like a record in an editor.
        if let Some(position) = first_invalid.filter(|&position| position <= first.len()) {
            return self.add_mistake(Kind::RecordInvalidFrontmatter, not_utf8(text, position));
        }
        let record_type = &self.types.all[self.folder_type];
        let message = format!(
            "{} has a name that starts with the ID {id}, but no frontmatter, because its first \
             line is not `---`.",
            self.path
        );
        let statuses = &record_type.statuses;
        let next_step = format!(
            "Start the file with a line `---`, then `id: {id}`, a `title:` and a `status:` ({}) on \
             a line each, then another line `---`. If it is not a record, start its name with \
             something else.",
            list_at_most(MOST_STATUSES, statuses, |(_, status)| excerpt(status))
        );
        let finding = Finding::new(Kind::RecordNoFrontmatter, message, next_step);
        self.findings.push(finding.in_file(self.path.exact()));
    }

    fn read_fields(&mut self, fields: &[Field], document: &Document, source: &mut Source) {
        let mut known: HashMap<&str, &Field> = HashMap::new();
        let mut repeated = HashSet::new();
        for field in fields {
            let name = field.name.as_str();
            if !REQUIRED.contains(&name) && !OPTIONAL.contains(&name) {
                continue;
            }
            let first = *known.entry(name).or_insert(field);
            if !std::ptr::eq(first, field) && repeated.insert(name) {
                self.add(
                    Kind::RecordInvalidField,
                    field.line,
                    format!(
                        "`{name}` is here for a second time, after line {}.",
                        first.line
                    ),
                    "Keep the right one, and remove the other.",
                );
            }
        }
        let missing: Vec<_> = REQUIRED
            .into_iter()
            .filter(|name| !known.contains_key(name))
            .collect();
        if !missing.is_empty() {
            let names = list_in_words(&missing, |name| format!("`{name}`"));
            let lines = list_in_words(&missing, |name| match *name {
                "id" => format!("`id: {}`", self.example_id()),
                "title" => "`title: A short title`".to_owned(),
                _ => format!("`status: {}`", self.example_status()),
            });
            let message = format!("{} lacks {names} in its frontmatter.", self.path);
            let next_step = format!("Add {lines} above the second line `---`.");
            let finding = Finding::new(Kind::RecordMissingField, message, next_step);
            self.findings.push(finding.in_file(self.path.exact()));
        }
        // Any use of the first one could report a mistake that the other corrects.
        known.retain(|name, _| !repeated.contains(name));
        let node_of = |name: &str| known.get(name).map(|field| &field.node);

        let id = node_of("id").and_then(|node| self.id(node));
        let title = node_of("title").and_then(|node| self.title(node));
        // Whichever type the author had in mind, if the ID and the name differ.
        let is_named_for_folder = source
            .name_id
            .as_deref()
            .and_then(|id| self.types.of_id(id))
            == Some(self.folder_type);
        let id_type = id.as_ref().and_then(|id| self.types.of_id(&id.text));
        let record_type = match id_type {
            Some(id_type) if !is_named_for_folder => id_type,
            _ => self.folder_type,
        };
        let status = node_of("status").and_then(|node| self.status(node, record_type));
        let date = node_of("date").and_then(|node| self.date(node));
        let paths = if repeated.contains("paths") {
            None
        } else {
            node_of("paths").map_or(Some(Vec::new()), |node| {
                self.texts("paths", node, "a pattern, such as `src/auth/**`")
            })
        };
        let supersedes = if repeated.contains("supersedes") {
            None
        } else {
            node_of("supersedes")
                .map_or(Some(Vec::new()), |node| self.supersedes(node, record_type))
        };
        let is_usable = id.is_some() && title.is_some() && status.is_some() && paths.is_some();
        match &supersedes {
            Some(ids) => ids.iter().for_each(|old| self.claim(old, !is_usable)),
            None => self.claim_all(document),
        }
        if let Some(id) = &id {
            self.check_place(id, record_type);
            source.id = Some((id.text.clone(), id.line));
        }

        if let (Some(id), Some(title), Some((status, group)), Some(paths)) =
            (id, title, status, paths)
        {
            source.record = Some(Record {
                id: id.text,
                title,
                status_line: status.line,
                status: status.text,
                group,
                date,
                paths,
                supersedes_line: known.get("supersedes").map_or(1, |field| field.line),
                supersedes: supersedes.unwrap_or_default(),
                file: self.path.clone(),
                record_type,
            });
        }
    }

    /// Reads a field that must have text.
    fn text(&mut self, name: &str, node: &Node) -> Option<Text> {
        let (problem, next_step) = match &node.value {
            Value::Text(text) => return Some(text.clone()),
            Value::Empty { comment: None } => {
                self.add(
                    Kind::RecordMissingField,
                    node.line,
                    format!("`{name}` is empty."),
                    "Write its value after the colon.",
                );
                return None;
            }
            Value::Empty {
                comment: Some(comment),
            } => {
                self.add(
                    Kind::RecordMissingField,
                    node.line,
                    format!(
                        "`{name}` is empty, because YAML takes `{}` for a comment.",
                        excerpt(comment)
                    ),
                    quotes_around(comment),
                );
                return None;
            }
            Value::List(_) => (
                format!("`{name}` is a list, but it must be text."),
                "Write one value after the colon. If it starts with a bracket, put quotes around \
                 it."
                .to_owned(),
            ),
            Value::Nested => (
                format!("`{name}` is a group of fields, but it must be text."),
                "Write one value after the colon. If it starts with a brace, put quotes around it."
                    .to_owned(),
            ),
            Value::Special(first) => (
                format!("`{name}` starts with `{first}`, which has a special meaning in YAML."),
                "Put quotes around the whole value.".to_owned(),
            ),
        };
        self.add(Kind::RecordInvalidField, node.line, problem, next_step);
        None
    }

    /// Reads a field that has a list of texts, or one text. Only the first mistake
    /// in it is reported.
    fn texts(&mut self, name: &str, node: &Node, item: &str) -> Option<Vec<Text>> {
        let items = match &node.value {
            Value::Empty { .. } => return Some(Vec::new()),
            Value::Text(text) => return Some(vec![text.clone()]),
            Value::List(items) => items.as_slice(),
            Value::Nested | Value::Special(_) => std::slice::from_ref(node),
        };
        let mut texts = Vec::new();
        for Node { line, value } in items {
            let (problem, next_step) = match value {
                Value::Text(text) => {
                    texts.push(text.clone());
                    continue;
                }
                Value::Empty { .. } => (
                    format!("an item of `{name}` is empty."),
                    format!("Write {item}, or remove the line."),
                ),
                Value::Special(first) => (
                    format!(
                        "a value in `{name}` starts with `{first}`, which has a special meaning in \
                         YAML."
                    ),
                    "Put quotes around the whole value.".to_owned(),
                ),
                Value::List(_) | Value::Nested => (
                    format!(
                        "`{name}` must be a list of texts, but this is a list or a group in it."
                    ),
                    format!(
                        "Write each item on a line of its own, as `  - ` and {item}. Put quotes \
                         around one that has a colon or brackets."
                    ),
                ),
            };
            self.add(Kind::RecordInvalidField, *line, problem, next_step);
            return None;
        }
        Some(texts)
    }

    fn id(&mut self, node: &Node) -> Option<Text> {
        let id = self.text("id", node)?;
        if self.types.of_id(&id.text).is_some() {
            return Some(id);
        }
        let example = self.example_id();
        self.add(
            Kind::RecordInvalidField,
            id.line,
            format!("`{}` is not an ID.", excerpt(&id.text)),
            format!(
                "Write `id: {example}`, or another ID that starts with `{}-` and has three or more \
                 digits.",
                self.types.all[self.folder_type].prefix
            ),
        );
        None
    }

    fn title(&mut self, node: &Node) -> Option<String> {
        let title = self.text("title", node)?;
        if let Some(comment) = &title.comment {
            let whole = format!("{} {comment}", title.text);
            self.add(
                Kind::RecordTitleCut,
                title.line,
                format!(
                    "the title is only `{}`, because YAML takes `{}` for a comment.",
                    excerpt(&title.text),
                    excerpt(comment)
                ),
                format!(
                    "{} If it is a comment, move it to a line of its own.",
                    quotes_around(&whole)
                ),
            );
        }
        let trimmed = title.text.trim();
        if trimmed.is_empty() {
            self.add(
                Kind::RecordMissingField,
                title.line,
                "`title` is empty.".to_owned(),
                "Write its value after the colon.",
            );
            return None;
        }
        Some(trimmed.to_owned())
    }

    fn status(&mut self, node: &Node, record_type: usize) -> Option<(Text, Group)> {
        let status = self.text("status", node)?;
        let record_type = &self.types.all[record_type];
        if let Some(group) = record_type.group_of(&status.text) {
            return Some((status, group));
        }
        let statuses = &record_type.statuses;
        let next_step = match nearest(&status.text, statuses.iter().map(|(_, own)| &**own)) {
            Some(status) => format!("Did you mean `{}`?", excerpt(status)),
            None => {
                let some = list_at_most(MOST_STATUSES, statuses, |(_, own)| {
                    format!("`{}`", excerpt(own))
                });
                format!("Write one of {some}.")
            }
        };
        self.add(
            Kind::RecordInvalidField,
            status.line,
            format!(
                "`{}` is not a status of the type `{}`.",
                excerpt(&status.text),
                record_type.name
            ),
            next_step,
        );
        None
    }

    fn date(&mut self, node: &Node) -> Option<String> {
        if let Value::Empty { .. } = node.value {
            return None;
        }
        let date = self.text("date", node)?;
        if is_date(&date.text) {
            return Some(date.text);
        }
        self.add(
            Kind::RecordInvalidField,
            date.line,
            format!("`{}` is not a date.", excerpt(&date.text)),
            "Write a day that exists as year, month and day, such as `2026-01-31`, or remove the \
             line.",
        );
        None
    }

    /// Reads the IDs that a record supersedes, or nothing if any is not one.
    fn supersedes(&mut self, node: &Node, record_type: usize) -> Option<Vec<String>> {
        let example = format!("an ID, such as `{}`", self.example_id());
        let ids = self.texts("supersedes", node, &example)?;
        let own_type = &self.types.all[record_type];
        if !ids.is_empty() && own_type.group_of(SUPERSEDED).is_none() {
            self.add(
                Kind::RecordInvalidField,
                node.line,
                format!(
                    "the type `{}` has no status `{SUPERSEDED}`, so its records cannot supersede \
                     others.",
                    own_type.name
                ),
                "Remove `supersedes`, and mention the other records in the text.",
            );
            return None;
        }
        if let Some(wrong) = ids.iter().find(|id| self.types.of_id(&id.text).is_none()) {
            self.add(
                Kind::RecordInvalidField,
                wrong.line,
                format!("`{}` in `supersedes` is not an ID.", excerpt(&wrong.text)),
                format!(
                    "Write each ID alone on a line, such as `  - {}-001`, below `supersedes:`.",
                    own_type.prefix
                ),
            );
            return None;
        }
        let mut known = HashSet::new();
        let ids = ids.into_iter().map(|id| id.text);
        Some(ids.filter(|id| known.insert(id.clone())).collect())
    }

    /// Checks that the file has the right name and is in the right folder.
    fn check_place(&mut self, id: &Text, record_type: usize) {
        let name = file_name(self.path);
        let stem = Path::new(&name)
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy();
        let rest = stem.strip_prefix(id.text.as_str());
        if !rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('-')) {
            let next_step = match &self.name_id {
                Some(other) if *other != id.text => format!(
                    "Correct whichever is wrong: the name, which starts with {other}, or the `id`."
                ),
                _ => format!("Start its name with `{}-`, or name it `{0}.md`.", id.text),
            };
            self.add(
                Kind::RecordWrongName,
                id.line,
                format!(
                    "the ID is {}, but the name of the file does not start with it.",
                    id.text
                ),
                next_step,
            );
        }
        if record_type != self.folder_type {
            let (own, here) = (
                &self.types.all[record_type],
                &self.types.all[self.folder_type],
            );
            self.add(
                Kind::RecordWrongFolder,
                id.line,
                format!(
                    "{} is an ID of the type `{}`, but this folder is for the type `{}`.",
                    id.text, own.name, here.name
                ),
                format!(
                    "Move the file to {}, or give it an ID that starts with `{}-`.",
                    printable(&own.folder),
                    here.prefix
                ),
            );
        }
    }

    /// An ID to show, which is the one in the file name if there is one.
    fn example_id(&self) -> String {
        let prefix = &self.types.all[self.folder_type].prefix;
        self.name_id
            .clone()
            .unwrap_or_else(|| format!("{prefix}-001"))
    }

    fn example_status(&self) -> String {
        let status = self.types.all[self.folder_type].statuses.first();
        excerpt(status.map_or("open", |(_, status)| status))
    }

    fn add(&mut self, kind: Kind, line: usize, problem: String, next_step: impl Into<String>) {
        let mistake = Mistake {
            line,
            problem,
            next_step: next_step.into(),
        };
        self.add_mistake(kind, mistake);
    }

    fn add_mistake(&mut self, kind: Kind, mistake: Mistake) {
        self.findings.push(finding(kind, self.path, mistake));
    }
}

impl Problem {
    pub fn cannot_be_read(path: &FilePath, error: &ReadError) -> Self {
        let (reason, next_step) = error.explain();
        Self {
            message: format!("{path} cannot be read: {reason}."),
            next_step: next_step.to_owned(),
            ..Self::default()
        }
    }

    /// All of it on one line.
    pub fn explain(&self) -> String {
        let more = match self.more {
            0 => String::new(),
            more => format!(" (and {} there)", count(more, "more problem")),
        };
        format!("{} {}{more}", self.message, self.next_step)
    }
}

/// Takes the first of the findings about one file, and counts the others.
fn first_problem(findings: &[Finding]) -> Problem {
    let first = findings.first().map(|first| Problem {
        message: first.message().to_owned(),
        next_step: first.next_step().to_owned(),
        line: first.line(),
        more: findings.len() - 1,
    });
    first.unwrap_or_default()
}

fn finding(kind: Kind, path: &FilePath, mistake: Mistake) -> Finding {
    let message = format!("{path}:{}: {}", mistake.line, mistake.problem);
    Finding::new(kind, message, mistake.next_step)
        .in_file(path.exact())
        .on_line(mistake.line)
}

fn not_utf8(text: &str, position: usize) -> Mistake {
    let before = text.as_bytes()[..position].iter();
    Mistake {
        line: before.filter(|&&byte| byte == b'\n').count() + 1,
        problem: "this line is not valid UTF-8, so the frontmatter cannot be read.".to_owned(),
        next_step: "Save the file as UTF-8.".to_owned(),
    }
}

/// Says to put quotes around a value, and shows how if it is short enough.
fn quotes_around(value: &str) -> String {
    if excerpt(value) == value {
        format!("Put quotes around it: `{}`.", frontmatter::quote(value))
    } else {
        "Put quotes around the whole value.".to_owned()
    }
}

/// Whether text is a day that exists, as `YYYY-MM-DD`.
pub fn is_date(text: &str) -> bool {
    let bytes = text.as_bytes();
    let is_shaped = bytes.len() == 10
        && bytes.iter().enumerate().all(|(index, byte)| match index {
            4 | 7 => *byte == b'-',
            _ => byte.is_ascii_digit(),
        });
    if !is_shaped {
        return false;
    }
    let number = |digits: &[u8]| {
        digits
            .iter()
            .fold(0, |sum, &digit| sum * 10 + u32::from(digit - b'0'))
    };
    let (year, month, day) = (
        number(&bytes[..4]),
        number(&bytes[5..7]),
        number(&bytes[8..]),
    );
    let is_leap = year.is_multiple_of(4) && !year.is_multiple_of(100) || year.is_multiple_of(400);
    let days = match month {
        2 if is_leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => 0,
    };
    (1..=days).contains(&day)
}

/// The note for a repository that has records but has not asked for checks.
fn not_checked(types: &Types, sources: &[Source], has_config: bool) -> Option<Finding> {
    if sources.is_empty() {
        return None;
    }
    let mut folders = Vec::new();
    for source in sources {
        let folder = types
            .of_folder(&source.file)
            .map(|own| &*types.all[own].folder);
        if let Some(folder) = folder.filter(|folder| !folders.contains(folder)) {
            folders.push(folder);
        }
    }
    let message = format!(
        "{} in {} {} not checked.",
        count(sources.len(), "record"),
        list_in_words(&folders, |folder| printable(folder)),
        if sources.len() == 1 { "is" } else { "are" },
    );
    let how = if has_config {
        format!("add a line `[records]` at the end of {}", config::FILE)
    } else {
        format!(
            "create {} at the top of the repository with a line `version = 1` and below it a line \
             `[records]`",
            config::FILE
        )
    };
    let next_step = format!(
        "To check the structure of records, {how}. The check then fails if any of them does not \
         follow Loadline's format."
    );
    Some(Finding::new(Kind::RecordNotChecked, message, next_step))
}

/// Finds files with the ID of an earlier one. Those named after another ID are left
/// out: the finding about their names covers a copy whose `id` was not changed.
fn repeated_ids(sources: &[Source]) -> Vec<Finding> {
    let mut first: HashMap<&str, &FilePath> = HashMap::new();
    let mut findings = Vec::new();
    for source in sources {
        let Some((id, line)) = &source.id else {
            continue;
        };
        if source.has_two_ids() {
            continue;
        }
        let other = *first.entry(id).or_insert(&source.file);
        if *other == source.file {
            continue;
        }
        let mistake = Mistake {
            line: *line,
            problem: format!("{id} is the ID of {other} too."),
            next_step: "Run `loadline renumber <file>` with the newer of the two, which gives it \
                        an ID that no record has, then correct whatever mentions it."
                .to_owned(),
        };
        findings.push(finding(Kind::RecordDuplicateId, &source.file, mistake));
    }
    findings
}

/// Checks that what records say about replacing each other agrees. Each mistake
/// is reported once, so a record that cannot be read is not called missing too,
/// and nothing is said that depends on which of two IDs or files was meant.
fn check_supersedes(
    types: &Types,
    sources: &[Source],
    claimed: &Claimed,
    known_only_by_file: &[&str],
) -> Vec<Finding> {
    let (doubtful, sure): (Vec<_>, Vec<_>) = sources.iter().partition(|own| own.has_two_ids());
    let doubtful_ids: HashSet<&str> = doubtful.into_iter().flat_map(Source::ids).collect();
    // How many files have each ID, apart from the doubtful ones.
    let mut files: HashMap<&str, usize> = HashMap::new();
    let ids = sure.iter().filter_map(|own| own.id());
    for id in ids.chain(known_only_by_file.iter().copied()) {
        *files.entry(id).or_default() += 1;
    }
    let exists = |id: &str| files.contains_key(id) || doubtful_ids.contains(id);
    // The records that an ID can only mean, with the position of each.
    let known: Vec<&Record> = sure
        .iter()
        .filter_map(|own| own.record.as_ref())
        .filter(|own| files[&*own.id] == 1)
        .collect();
    let positions = known.iter().enumerate().map(|(at, own)| (&*own.id, at));
    let positions: HashMap<&str, usize> = positions.collect();
    let position = |id: &str| positions.get(id).copied();
    let all = sources.iter().filter_map(|own| own.record.as_ref());
    let superseded = all.filter(|own| own.status == SUPERSEDED);
    let superseded: HashSet<&str> = superseded.map(|own| &*own.id).collect();

    let targets = |own: &&Record| {
        own.supersedes
            .iter()
            .filter_map(|id| position(id))
            .collect()
    };
    let edges: Vec<Vec<usize>> = known.iter().map(targets).collect();
    let mut findings = Vec::new();
    let mut in_loop = vec![None; known.len()];
    for (number, members) in loops(&edges).iter().enumerate() {
        for &member in members {
            in_loop[member] = Some(number);
        }
        // Someone may have meant the doubtful file, and then there is no loop.
        if members
            .iter()
            .any(|&at| doubtful_ids.contains(&*known[at].id))
        {
            continue;
        }
        let start = known[members[0]];
        let (problem, next_step) = if members.len() == 1 {
            (
                format!("{} supersedes itself.", start.id),
                "Remove its own ID from `supersedes`.",
            )
        } else {
            let names = list_in_words(members, |&at| known[at].id.clone());
            (
                format!("{names} supersede each other in a loop, so none of them is the latest."),
                "Remove from `supersedes` in each record the IDs of newer ones.",
            )
        };
        let mistake = Mistake {
            line: start.supersedes_line,
            problem,
            next_step: next_step.to_owned(),
        };
        findings.push(finding(Kind::RecordSupersedesLoop, &start.file, mistake));
    }

    let mut reported = HashSet::new();
    for source in sources {
        let Some(record) = &source.record else {
            continue;
        };
        // An ID that may be wrong would only confuse here.
        let name = if source.has_two_ids() {
            record.file.to_string()
        } else {
            record.id.clone()
        };
        let targets = record.supersedes.iter().map(String::as_str);
        let missing: Vec<_> = targets.clone().filter(|id| !exists(id)).collect();
        if !missing.is_empty() {
            let does = if missing.len() == 1 { "does" } else { "do" };
            let mistake = Mistake {
                line: record.supersedes_line,
                problem: format!(
                    "{name} supersedes {}, which {does} not exist.",
                    list_in_words(&missing, |id| (*id).to_owned())
                ),
                next_step: "Correct the ID, or remove it from `supersedes`.".to_owned(),
            };
            findings.push(finding(
                Kind::RecordSupersedesMissing,
                &record.file,
                mistake,
            ));
        }
        let own_position = position(&record.id).filter(|_| !source.has_two_ids());
        let own_loop = own_position.and_then(|at| in_loop[at]);
        for id in targets {
            let Some(position) = position(id) else {
                continue;
            };
            let is_same_loop = own_loop.is_some() && own_loop == in_loop[position];
            if is_same_loop || superseded.contains(id) || !reported.insert(id) {
                continue;
            }
            let target = known[position];
            let target_type = &types.all[target.record_type];
            if target_type.group_of(SUPERSEDED).is_none() {
                let mistake = Mistake {
                    line: record.supersedes_line,
                    problem: format!(
                        "{name} supersedes {id}, but the type `{}` has no status `{SUPERSEDED}`.",
                        target_type.name
                    ),
                    next_step: format!(
                        "Remove {id} from `supersedes`, and mention it in the text."
                    ),
                };
                findings.push(finding(Kind::RecordInvalidField, &record.file, mistake));
                continue;
            }
            let mistake = Mistake {
                line: target.status_line,
                problem: format!(
                    "the status of {id} is `{}`, but {name} supersedes it.",
                    printable(&target.status)
                ),
                next_step: format!(
                    "Change it to `{SUPERSEDED}`, or remove {id} from `supersedes` in {}.",
                    record.file
                ),
            };
            findings.push(finding(Kind::RecordNotSuperseded, &target.file, mistake));
        }
    }
    for source in sources.iter().filter(|own| !own.has_two_ids()) {
        let Some(record) = &source.record else {
            continue;
        };
        if record.status == SUPERSEDED && !claimed.contains_key(&record.id) {
            let mistake = Mistake {
                line: record.status_line,
                problem: format!(
                    "the status of {} is `{SUPERSEDED}`, but no record supersedes it.",
                    record.id
                ),
                next_step: format!(
                    "Add {} to `supersedes` in the record that replaces it, or change the status.",
                    record.id
                ),
            };
            findings.push(finding(Kind::RecordSupersededByNone, &record.file, mistake));
        }
    }
    findings
}

/// Finds the groups of nodes that lead back to themselves, each in order. This is
/// Kosaraju's algorithm. It never calls itself, because a chain of records may be
/// long enough to use up the stack.
fn loops(edges: &[Vec<usize>]) -> Vec<Vec<usize>> {
    // Each node after all that it leads to, except back in a loop.
    let mut finished = Vec::with_capacity(edges.len());
    let mut seen = vec![false; edges.len()];
    for start in 0..edges.len() {
        let mut path = vec![(start, 0)];
        if std::mem::replace(&mut seen[start], true) {
            continue;
        }
        while let Some((node, next)) = path.last_mut() {
            if let Some(&target) = edges[*node].get(*next) {
                *next += 1;
                if !std::mem::replace(&mut seen[target], true) {
                    path.push((target, 0));
                }
            } else {
                finished.push(*node);
                path.pop();
            }
        }
    }
    let mut backwards = vec![Vec::new(); edges.len()];
    for (from, targets) in edges.iter().enumerate() {
        for &to in targets {
            backwards[to].push(from);
        }
    }
    let mut found = Vec::new();
    for &start in finished.iter().rev() {
        // Now `seen` is the other way round.
        if !std::mem::replace(&mut seen[start], false) {
            continue;
        }
        let mut members = vec![start];
        let mut next = 0;
        while let Some(&node) = members.get(next) {
            next += 1;
            for &source in &backwards[node] {
                if std::mem::replace(&mut seen[source], false) {
                    members.push(source);
                }
            }
        }
        members.sort_unstable();
        if members.len() > 1 || edges[start].contains(&start) {
            found.push(members);
        }
    }
    found.sort_unstable();
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The records of a repository with these files, as the other commands will
    /// see them.
    fn load(files: &[(&str, &str)]) -> Records {
        load_in(tempfile::tempdir().unwrap().path(), files).1
    }

    /// The same, in a folder that stays.
    fn load_in(folder: &Path, files: &[(&str, &str)]) -> (Repo, Records) {
        for (path, text) in files {
            let path = folder.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let paths: Vec<_> = files.iter().map(|&(path, _)| path).collect();
        let repo = Repo::with_files(folder, &paths);
        let config = Config::load(&repo).unwrap_or_else(|error| panic!("{error}"));
        let records = Records::load(&repo, &config);
        (repo, records)
    }

    /// E-087. Keeping every body could fill the memory.
    #[test]
    fn a_body_is_read_when_it_is_needed() {
        let folder = tempfile::tempdir().unwrap();
        let path = "docs/decisions/D-012-x.md";
        let text = "---\nid: D-012\ntitle: x\nstatus: open\n---\r\n\r\nOld.";
        let (repo, records) = load_in(folder.path(), &[(path, text)]);
        let body = || records.all()[0].body(&repo);
        assert_eq!(body().unwrap(), "\r\nOld.");
        let changed = [text.replace("Old.", "New ").as_bytes(), b"\xe9\n"].concat();
        std::fs::write(folder.path().join(path), changed).unwrap();
        assert_eq!(body().unwrap(), "\r\nNew \u{fffd}\n");
        std::fs::write(folder.path().join(path), "All of it.").unwrap();
        assert_eq!(body().unwrap(), "All of it.");
        std::fs::remove_file(folder.path().join(path)).unwrap();
        assert!(matches!(body(), Err(ReadError::Missing)));
    }

    #[test]
    fn a_record_has_everything_from_its_file() {
        let text = "\u{feff}---\r\nid: D-012\r\ntitle: ' Keep sessions: é '\r\nstatus: accepted\r\n\
                    date: 2026-12-24\r\npaths:\r\n  - src/auth/**\r\n  - \"*.md\"\r\n\
                    supersedes: [D-004, D-003, D-004]\r\nowner: {name: x}\r\n---\r\n\r\nWhy.\r\n";
        let records = load(&[("docs/decisions/old/D-012.md", text)]);
        let [record] = records.all() else {
            panic!("{}", records.all().len());
        };
        assert_eq!(record.id, "D-012");
        assert_eq!(record.title, "Keep sessions: é");
        assert_eq!(
            (record.status.as_str(), record.group),
            ("accepted", Group::Active)
        );
        assert_eq!(record.date.as_deref(), Some("2026-12-24"));
        let paths: Vec<_> = record
            .paths
            .iter()
            .map(|own| (own.line, &*own.text))
            .collect();
        assert_eq!(paths, [(7, "src/auth/**"), (8, "*.md")]);
        assert_eq!(&text[record.paths[1].place.clone()], "\"*.md\"");
        assert_eq!(record.supersedes, ["D-004", "D-003"]);
        assert_eq!(record.file.to_string(), "docs/decisions/old/D-012.md");
        assert!(records.unreadable().is_empty());
        assert_eq!(records.with_id("D-012").count(), 1);
        assert_eq!(records.with_id("D-004").count(), 0);
    }

    /// Later commands name every one of these, so none may be missing.
    #[test]
    fn records_that_cannot_be_read_are_listed_with_their_ids() {
        let good = "---\nid: D-009\ntitle: x\nstatus: open\n---\n";
        let files = [
            // The ID comes from the field, although the name differs.
            (
                "docs/decisions/D-001-x.md",
                "---\nid: D-101\ntitle: x\nstatus: y\n---\n",
            ),
            // From the name.
            ("docs/decisions/D-002-x.md", "---\nid: [\n---\n"),
            (
                "docs/decisions/D-003-x.md",
                "---\ntitle: x\nstatus: open\n---\n",
            ),
            // From the text.
            ("docs/decisions/a.md", "---\nid: D-004\ntitle: a: b\n---\n"),
            // Not known.
            (
                "docs/decisions/b.md",
                "---\nid: D-5\ntitle: x\nstatus: open\n---\n",
            ),
            (
                "docs/decisions/c.md",
                "---\nid: D-006\ntitle: x\nstatus: open\npaths: [*x]\n---\n",
            ),
            // An ordinary file, unless records are checked.
            ("docs/decisions/D-007-x.md", "# x"),
            ("docs/decisions/D-009-x.md", good),
            ("docs/decisions/D-009-y.md", good),
        ];
        let listed = |records: &Records| -> Vec<_> {
            let unreadable = records.unreadable().iter();
            unreadable
                .map(|own| (file_name(&own.file), own.id.clone()))
                .collect()
        };
        let mut expected: Vec<_> = [
            ("D-001-x.md", Some("D-101")),
            ("D-002-x.md", Some("D-002")),
            ("D-003-x.md", Some("D-003")),
            ("a.md", Some("D-004")),
            ("b.md", None),
            ("c.md", Some("D-006")),
        ]
        .map(|(name, id)| (name.to_owned(), id.map(str::to_owned)))
        .into();
        let records = load(&files);
        assert_eq!(listed(&records), expected);
        assert_eq!(records.with_id("D-009").count(), 2);

        let checked = [&files[..], &[("loadline.toml", "version = 1\n[records]")]].concat();
        expected.insert(3, ("D-007-x.md".to_owned(), Some("D-007".to_owned())));
        assert_eq!(listed(&load(&checked)), expected);
    }

    #[test]
    fn an_id_is_a_whole_word() {
        let types = crate::config::default_types();
        let types = Types::new(&types);
        for (name, id) in [
            ("D-012-x.md", Some("D-012")),
            ("D-0123.md", Some("D-0123")),
            ("D-012_x.md", Some("D-012")),
            ("D-012", Some("D-012")),
            ("D-012x.md", None),
            ("D-012é.md", None),
            ("D-12-x.md", None),
            ("d-012-x.md", None),
            ("X-012-x.md", None),
            ("D--012.md", None),
            ("D-٣٣٣.md", None),
        ] {
            assert_eq!(types.id_at_start(name), id, "{name}");
        }
        let text = "[D-001, \"B-002\"] D-003x XD-004 D-005-x D-06 (E-007)";
        let ids: Vec<_> = types.ids_in(text).collect();
        assert_eq!(ids, ["D-001", "B-002", "E-007"]);
    }

    #[test]
    fn dates_must_exist() {
        for date in ["2026-12-24", "2024-02-29", "2000-02-29", "2026-04-30"] {
            assert!(is_date(date), "{date}");
        }
        for date in [
            "2026-02-29",
            "1900-02-29",
            "2026-04-31",
            "2026-13-01",
            "2026-00-10",
            "2026-01-00",
            "2026-1-1",
            "26-01-01",
            "2026/01/01",
            "2026-01-01T00:00:00Z",
            "24.12.2026",
            "é026-1-01",
        ] {
            assert!(!is_date(date), "{date}");
        }
    }

    #[test]
    fn loops_are_found_however_they_are_joined() {
        // 0 and 1 are a loop, which leads to another of 2, 3 and 4. 5 leads to
        // itself, and 6 only to others.
        let edges = [
            vec![1],
            vec![0, 2],
            vec![3],
            vec![4],
            vec![2],
            vec![5],
            vec![0, 5],
            vec![],
        ];
        let expected = [vec![0, 1], vec![2, 3, 4], vec![5]];
        assert_eq!(loops(&edges), expected);
    }

    /// Thousands of records may each lead to all the others, so a list in every one of
    /// these would fill the memory.
    #[test]
    fn where_a_trail_is_lost_takes_no_more_than_two_references() {
        assert_eq!(size_of::<Lost>(), 2 * size_of::<usize>());
    }

    #[test]
    fn a_very_long_chain_does_not_use_up_the_stack() {
        let length = 200_000;
        let mut edges: Vec<_> = (1..length).map(|next| vec![next]).collect();
        edges.push(Vec::new());
        assert!(loops(&edges).is_empty());
        edges[length - 1].push(0);
        assert_eq!(loops(&edges)[0].len(), length);
    }
}
