//! The `init` command: sets up Loadline in a repository, so that `check` passes straight
//! after. It works out everything first, on a view of the repository as it will be, and
//! then writes all of it or nothing. Its children: `init/block.rs` has the text for agents,
//! and `init/table.rs` decides about the `[records]` table.

mod block;
mod table;

use std::collections::HashMap;
use std::fmt::Write;
use std::path::Path;

use crate::check::{self, Report};
use crate::config::{self, BASELINE_FILE, Baseline, Config, FILE as CONFIG_FILE, Growth, line_for};
use crate::findings::{Finding, Findings, Kind, Severity};
use crate::hook;
use crate::imports::Imports;
use crate::measure::{self, Measured};
use crate::records::Records;
use crate::repo::{Change, FilePath, ReadError, Repo};
use crate::text::{count, list_in_words, thousands};
use crate::tokens;
use crate::writing::{self, Written};

const AGENTS_FILE: &str = "AGENTS.md";
const CLAUDE_FILE: &str = "CLAUDE.md";
/// The other place where Claude Code looks for the instructions of a project.
const CLAUDE_FILE_IN_FOLDER: &str = ".claude/CLAUDE.md";
/// What one person adds to them, usually ignored by Git. It stops Claude Code from reading
/// AGENTS.md too, but only for whoever has it.
const PERSONAL_CLAUDE_FILE: &str = "CLAUDE.local.md";
const IMPORT: &str = "@AGENTS.md";
/// The most files that a list names.
const MOST_LISTED: usize = 20;

/// Everything that `init` would do, and what it has to say about it.
pub struct Setup {
    files: Vec<NewFile>,
    output: String,
    /// What `check` finds afterwards, if nothing else changes.
    expected: Report,
    /// Whether Git ignores some of the files, which `output` says.
    has_ignored: bool,
    /// Only if a hook was asked for.
    hook: Option<Hook>,
}

struct Hook {
    /// Whether to create it, or why that is not possible.
    is_new: Result<bool, String>,
    /// What to say if there is no hook in the end.
    output_without: String,
}

/// A file to write.
struct NewFile {
    /// Its real path.
    path: FilePath,
    /// Its contents until now, if it exists.
    old: Option<Vec<u8>>,
    new: Vec<u8>,
}

/// A repository, with or without some of the changes, and what `check` says about it.
struct View {
    repo: Repo,
    config: Config,
    records: Records,
    report: Report,
}

/// What is said about one run.
#[derive(Default)]
struct Notes {
    /// What was written, one for each file.
    done: Vec<String>,
    /// What is left to do, in this order.
    steps: Vec<String>,
}

/// Works out what `init` does here, and writes nothing. The error is safe to print, and is
/// the one that `Setup::write` would give, as far as anybody can tell before.
pub fn plan(
    repo: &Repo,
    config: &Config,
    records: &Records,
    with_hook: bool,
) -> Result<Setup, String> {
    for name in [AGENTS_FILE, CLAUDE_FILE, CONFIG_FILE, BASELINE_FILE] {
        check_name(repo, name)?;
    }
    let before = check::run(repo, config, records, false);
    let sizes_before = sizes(repo)?;
    let mut notes = Notes::default();
    let mut files: Vec<NewFile> = Vec::new();

    let agents = add_block(repo, &mut notes)?;
    let agents_path = match &agents {
        Some(own) => own.path.clone(),
        None => at_the_top(AGENTS_FILE),
    };
    files.extend(agents);
    files.extend(create_claude_file(repo, &mut notes));

    let old_baseline = config.baseline();
    if let Some(old) = old_baseline {
        let now = with(repo, &files);
        let is_created = |path: &FilePath| {
            let real = now.locate(path).ok();
            let mut created = files.iter().filter(|own| own.old.is_none());
            created.any(|own| Some(&own.path) == real.as_ref())
        };
        let grown = growths(&sizes_before, &sizes(&now)?, is_created);
        files.extend(make_room(repo, old, &grown, &mut notes)?);
    }

    // Nothing that this writes cites an ID.
    let unknown = match config.record_limit() {
        None => table::unknown_ids(repo, config, records),
        Some(_) => Vec::new(),
    };
    if !config.has_file() {
        let now = View::of(with(repo, &files))?;
        let with_table = NewFile::create(CONFIG_FILE, config::new_file(true));
        let later = View::of(with(&now.repo, [&with_table]))?;
        let errors = table::count_errors(&later, &now.report, old_baseline.is_some());
        let (file, how) = if unknown.is_empty() && errors == 0 {
            let how = "with the `[records]` table, so `loadline check` looks at records, citations \
                       and links too";
            (with_table, how.to_owned())
        } else {
            let reason = table::explain(&unknown, errors);
            let file = NewFile::create(CONFIG_FILE, config::new_file(false));
            (
                file,
                format!("without the `[records]` table, because {reason}"),
            )
        };
        files.push(file);
        notes.done.push(format!("{CONFIG_FILE}: created, {how}"));
    }

    if old_baseline.is_none() {
        let sizes = sizes(&with(repo, &files))?;
        files.push(first_baseline(&sizes_before, &sizes, &mut notes)?);
    }

    // The baseline comes first. If something kills Loadline half way, the next run finds
    // room for what is not there yet, rather than a file that has grown without any.
    files.sort_by_key(|own| own.path != at_the_top(BASELINE_FILE));
    let changes: Vec<_> = files.iter().map(NewFile::change).collect();
    repo.check_changes(&changes)?;
    drop(changes);

    let after = View::of(with(repo, &files))?;
    let ignored = explain_ignored(repo, &agents_path, &files, &mut notes);
    explain_claude_file(&after, &mut notes)?;
    explain_errors(&after.report, &before, &mut notes);
    if after.config.record_limit().is_none() {
        notes.steps.extend(table::steps(&after, &unknown)?);
    }
    let mut output = describe(repo, &files, &notes);
    let hook = with_hook.then(|| {
        let is_new = hook::plan(repo).map(|own| {
            notes.done.extend(own.done);
            notes.steps.extend(own.step);
            own.is_new
        });
        let with_hook = describe(repo, &files, &notes);
        Hook {
            is_new,
            output_without: std::mem::replace(&mut output, with_hook),
        }
    });
    Ok(Setup {
        files,
        output,
        hook,
        expected: after.report,
        has_ignored: ignored,
    })
}

impl Setup {
    /// Says what `write` would do.
    pub fn preview(self) -> Result<Written, String> {
        const NOTHING: &str = "Nothing was written, because of --dry-run.";
        let command = match &self.hook {
            Some(Hook {
                is_new: Err(reason),
                output_without,
            }) => {
                return Err(format!(
                    "the pre-commit hook could not be installed. {reason}\n\n{NOTHING} This is what \
                     `loadline init` would say:\n\n{output_without}"
                ));
            }
            Some(_) => "loadline init --hook",
            None => "loadline init",
        };
        let output = if self.is_changing() {
            format!(
                "{NOTHING} This is what `{command}` would say:\n\n{}",
                self.output
            )
        } else {
            self.output
        };
        Ok(Written {
            output,
            notes: Vec::new(),
            is_changed: false,
        })
    }

    /// Writes every file, or none, and then the hook. The error is safe to print.
    pub fn write(self, repo: &Repo) -> Result<Written, String> {
        let is_changed = self.is_changing();
        let notes: Vec<_> = self.write_files(repo)?.into_iter().collect();
        if let Some(hook) = self.hook {
            let installed = hook
                .is_new
                .and_then(|is_new| if is_new { hook::install(repo) } else { Ok(()) });
            installed.map_err(|reason| {
                let rest = [&[hook.output_without], &notes[..]].concat();
                format!(
                    "the pre-commit hook could not be installed. {reason}\n\nEverything else is \
                     done. This is what `loadline init` says:\n\n{}",
                    rest.join("\n")
                )
            })?;
        }
        Ok(Written {
            output: self.output,
            notes,
            is_changed,
        })
    }

    fn is_changing(&self) -> bool {
        let hook = self.hook.as_ref();
        !self.files.is_empty() || hook.is_some_and(|own| own.is_new == Ok(true))
    }

    /// Returns what `check` finds that nobody expected.
    fn write_files(&self, repo: &Repo) -> Result<Option<String>, String> {
        if self.files.is_empty() {
            return Ok(None);
        }
        let changes: Vec<_> = self.files.iter().map(NewFile::change).collect();
        repo.write(&changes)?;
        let is_known = |own: &Finding| {
            let is_about_ignored = matches!(
                own.kind(),
                Kind::ConfigIgnored | Kind::BaselineIgnored | Kind::BaselineNotNeeded
            );
            self.has_ignored && is_about_ignored
        };
        let written = name_files(&self.files);
        let was = if self.files.len() == 1 { "was" } else { "were" };
        let written = format!("{written} {was}");
        Ok(writing::explain_rest_after(
            &self.expected,
            written,
            is_known,
        ))
    }
}

impl NewFile {
    fn create(name: &str, text: String) -> Self {
        Self {
            path: at_the_top(name),
            old: None,
            new: text.into_bytes(),
        }
    }

    fn change(&self) -> Change<'_> {
        let (path, new) = (&self.path, self.new.as_slice());
        match &self.old {
            Some(old) => Change::Replace { path, old, new },
            None => Change::Create { path, new },
        }
    }
}

impl View {
    /// Looks at a repository as every command does.
    fn of(repo: Repo) -> Result<Self, String> {
        let config = Config::load(&repo).map_err(|error| error.to_string())?;
        Ok(Self::with_config(repo, config))
    }

    fn with_config(repo: Repo, config: Config) -> Self {
        let records = Records::load(&repo, &config);
        let report = check::run(&repo, &config, &records, false);
        Self {
            repo,
            config,
            records,
            report,
        }
    }

    fn load_config(&self) -> Result<Config, String> {
        Config::load(&self.repo).map_err(|error| error.to_string())
    }
}

fn at_the_top(name: &str) -> FilePath {
    FilePath::from_the_top(Path::new(name))
}

/// The repository as it would be with these files.
fn with<'f>(repo: &Repo, files: impl IntoIterator<Item = &'f NewFile>) -> Repo {
    let files = files.into_iter();
    repo.with(files.map(|own| (&own.path, own.new.as_slice())))
}

/// The size of every file that has a limit, or will have one once records are checked, so
/// that adding the `[records]` table later brings no error about length.
fn sizes(repo: &Repo) -> Result<Vec<Measured>, String> {
    let config = Config::load(repo).map_err(|error| error.to_string())?;
    let config = config.with_records_checked();
    let records = Records::load(repo, &config);
    Ok(measure::known(repo, &config, &records))
}

/// Stops where a file seems to be missing, but writing a new one would harm the one that
/// other people have.
fn check_name(repo: &Repo, name: &str) -> Result<(), String> {
    let path = at_the_top(name);
    if repo.left_out().contains(&path) {
        // Git Bash on Windows would turn the argument `/AGENTS.md` into a path of Windows, and
        // Git accepts one only in some folders and modes. This works in all of them.
        return Err(format!(
            "{name} is not here, because a sparse checkout left it out. Get it with `echo /{name} \
             | git sparse-checkout add --stdin`, then run this again. Nothing was changed."
        ));
    }
    if let Some(other) = repo.in_other_case(name) {
        return Err(format!(
            "this repository has {other}, but the name has to be {name}, with the same upper and \
             lower case letters, or it is not found on every system. At the top of the \
             repository, rename it with `git mv {other} {name}`, or without `git` if Git does not \
             track it. Then run this again. Nothing was changed."
        ));
    }
    let is_missing = matches!(repo.locate(name), Err(ReadError::Missing));
    if is_missing && repo.absent().any(|own| own == path.as_ref()) {
        return Err(format!(
            "{name} was deleted, but Git still tracks it. At the top of the repository, bring it \
             back with `git restore {name}`. Or, if it should go, run `git rm --cached {name}` \
             there. Then run this again. Nothing was changed."
        ));
    }
    Ok(())
}

/// Puts the block for agents into the file that AGENTS.md is or leads to. Nothing if it is
/// there already.
fn add_block(repo: &Repo, notes: &mut Notes) -> Result<Option<NewFile>, String> {
    let read = repo.locate_and_read(AGENTS_FILE);
    let (path, old) = match read {
        Err(ReadError::Missing) => (at_the_top(AGENTS_FILE), None),
        Ok((path, contents)) => (path, Some(contents)),
        Err(error) => {
            let (reason, next_step) = error.explain();
            let sparse = match error {
                ReadError::BrokenLink if !repo.left_out().is_empty() => {
                    " If a sparse checkout left out what it leads to, get that first."
                }
                _ => "",
            };
            return Err(format!(
                "{AGENTS_FILE} cannot be read: {reason}. {next_step}{sparse} Nothing was changed."
            ));
        }
    };
    let is_new = old.is_none();
    let name = if path == at_the_top(AGENTS_FILE) {
        AGENTS_FILE.to_owned()
    } else {
        format!("{path} (which {AGENTS_FILE} leads to)")
    };
    let old = old.unwrap_or_default();
    let is_text = !tokens::is_binary(&old);
    let text = std::str::from_utf8(&old).ok().filter(|_| is_text);
    let Some(text) = text else {
        return Err(format!(
            "{path} is not valid UTF-8, so Loadline cannot add its block to it. Save it as UTF-8. \
             Nothing was changed."
        ));
    };
    let Some(placed) = block::place(&path.to_string(), text)? else {
        return Ok(None);
    };
    notes.done.push(match placed.lost {
        None if is_new => format!("{name}: created, with the block of Loadline for agents"),
        None => format!("{name}: the block of Loadline for agents, added at the end"),
        Some(lost) => format!("{name}: {}", block::explain_lost(&lost)),
    });
    Ok(Some(NewFile {
        new: placed.text.into_bytes(),
        old: (!is_new).then_some(old),
        path,
    }))
}

/// Creates CLAUDE.md with an import of AGENTS.md, if Claude Code has no instructions of its
/// own here. Since 2.1.277 it reads AGENTS.md in that case, but not in every session, and
/// older versions never do.
fn create_claude_file(repo: &Repo, notes: &mut Notes) -> Option<NewFile> {
    let folder_file = at_the_top(CLAUDE_FILE_IN_FOLDER);
    let is_missing = matches!(repo.locate(CLAUDE_FILE), Err(ReadError::Missing));
    // One that Git ignores belongs to one person.
    if !is_missing || is_listed(repo, &folder_file) {
        return None;
    }
    // Next to a CLAUDE.md at the top, it would stop reading these.
    if let Some(other) = find_other_agents_file(repo) {
        // Only the first run has something to say about it.
        if !notes.done.is_empty() {
            notes.done.push(format!(
                "{CLAUDE_FILE}: not created, although there is none, because with one Claude Code \
                 would no longer read {other}. Without one, it reads every {AGENTS_FILE}, from \
                 version 2.1.277 on, for everybody who has no {PERSONAL_CLAUDE_FILE}"
            ));
        }
        return None;
    }
    notes.done.push(format!(
        "{CLAUDE_FILE}: created, with the line `{IMPORT}`, so that Claude Code loads {AGENTS_FILE} \
         in every version"
    ));
    Some(NewFile::create(CLAUDE_FILE, format!("{IMPORT}\n")))
}

fn is_listed(repo: &Repo, path: &FilePath) -> bool {
    repo.files().binary_search(path).is_ok()
}

/// An AGENTS.md in a folder without a CLAUDE.md, which Claude Code reads only while there is
/// no CLAUDE.md above it. A CLAUDE.local.md in that folder stops it too, but counts only if
/// everybody has it.
fn find_other_agents_file(repo: &Repo) -> Option<&FilePath> {
    repo.files().iter().find(|own| {
        let path = own.as_ref();
        let is_below = path.parent().is_some_and(|own| own != Path::new(""));
        let has_own = || {
            let beside = |name| FilePath::from_the_top(&path.with_file_name(name));
            is_listed(repo, &beside(CLAUDE_FILE))
                || is_listed(repo, &beside(CLAUDE_FILE_IN_FOLDER))
                || repo.is_tracked(&beside(PERSONAL_CLAUDE_FILE))
        };
        path.file_name() == Some(AGENTS_FILE.as_ref()) && is_below && !has_own()
    })
}

/// How much each file grew through what this run writes. `is_created` says whether a path
/// leads to a file that it creates, all of which is Loadline's own text.
fn growths(
    before: &[Measured],
    after: &[Measured],
    is_created: impl Fn(&FilePath) -> bool,
) -> Vec<Growth> {
    let counted = |own: &Measured| own.counted().unwrap_or(own.tokens);
    let old: HashMap<_, _> = before.iter().map(|own| (&own.path, own)).collect();
    let mut grown = Vec::new();
    // By how much AGENTS.md is more than it may be, if it was before this run already. What
    // loads it must not get room for that. With room for the rest, its error covers them.
    let agents = at_the_top(AGENTS_FILE);
    let allowed = |own: &Measured| own.limit.max(own.baseline.unwrap_or(0));
    let excess_of = |own: &Measured| counted(own).saturating_sub(allowed(own));
    let new_agents = after.iter().find(|own| own.path == agents);
    let excess = match (old.get(&agents), new_agents) {
        (Some(old), Some(new)) if excess_of(old) > 0 => excess_of(new),
        _ => 0,
    };
    for own in after {
        let size = counted(own);
        let (before, after) = match old.get(&own.path) {
            Some(old) => (counted(old), size),
            None if is_created(&own.path) => (0, size.saturating_sub(excess)),
            None => continue,
        };
        if after > before {
            grown.push(Growth {
                path: own.path.clone(),
                limit: own.limit,
                before,
                after,
            });
        }
    }
    grown
}

/// Makes room in the baseline for what this run writes, and for nothing else.
fn make_room(
    repo: &Repo,
    baseline: &Baseline,
    grown: &[Growth],
    notes: &mut Notes,
) -> Result<Option<NewFile>, String> {
    let (text, raised) = baseline
        .with_room_for_own_text(grown)
        .map_err(|error| format!("{error} Nothing was changed."))?;
    if raised.is_empty() {
        return Ok(None);
    }
    let raised: Vec<_> = raised
        .iter()
        .map(|own| {
            let new = count(own.new, "token");
            match own.old {
                Some(old) => format!("{}: raised from {} to {new}", own.path, thousands(old)),
                None => format!("{}: a new entry of {new}", own.path),
            }
        })
        .collect();
    notes.done.push(format!(
        "{BASELINE_FILE}: room for what this wrote, and for nothing else:{}",
        list_lines(&raised)
    ));
    let path = repo.locate(BASELINE_FILE);
    Ok(Some(NewFile {
        path: path.unwrap_or_else(|_| at_the_top(BASELINE_FILE)),
        old: Some(baseline.text().as_bytes().to_owned()),
        new: text.into_bytes(),
    }))
}

/// The first baseline, with every file that is over its limit now.
fn first_baseline(
    before: &[Measured],
    sizes: &[Measured],
    notes: &mut Notes,
) -> Result<NewFile, String> {
    let old: HashMap<_, _> = before.iter().map(|own| (&own.path, own.tokens)).collect();
    // The file cannot hold a path that is not Unicode, so `check` goes on to fail for it.
    let is_nameable = |own: &&Measured| own.path.as_ref().to_str().is_some();
    let over = sizes.iter().filter(|own| own.is_over());
    let over: Vec<_> = over.filter(is_nameable).collect();
    let entries: Vec<_> = over.iter().map(|own| (&own.path, own.tokens)).collect();
    let text = Baseline::first(&entries)?;
    notes.done.push(if over.is_empty() {
        format!("{BASELINE_FILE}: created, without entries, because no file is over its limit")
    } else {
        let entries: Vec<_> = over
            .iter()
            .map(|own| {
                let old = old.get(&own.path).copied();
                let grown = old.map_or(0, |old| own.tokens.saturating_sub(old));
                let grown = match grown {
                    0 => String::new(),
                    _ => format!(", {} of them from this", thousands(grown)),
                };
                format!(
                    "{}: {}{grown}, over the limit of {}",
                    own.path,
                    count(own.tokens, "token"),
                    thousands(own.limit)
                )
            })
            .collect();
        format!(
            "{BASELINE_FILE}: created, with the files that are too long already. They may stay so, \
             but not grow:{}",
            list_lines(&entries)
        )
    });
    Ok(NewFile::create(BASELINE_FILE, text))
}

fn list_lines(items: &[String]) -> String {
    let mut text = String::new();
    for own in items.iter().take(MOST_LISTED) {
        let _ = write!(text, "\n    {own}");
    }
    if items.len() > MOST_LISTED {
        let more = thousands(items.len() - MOST_LISTED);
        let _ = write!(text, "\n    and {more} more");
    }
    text
}

/// Names the files of Loadline that nobody else would get. Says whether there are any.
fn explain_ignored(repo: &Repo, agents: &FilePath, files: &[NewFile], notes: &mut Notes) -> bool {
    let mut paths: Vec<_> = files.iter().map(|own| own.path.clone()).collect();
    paths.push(agents.clone());
    paths.extend([AGENTS_FILE, CLAUDE_FILE, CONFIG_FILE, BASELINE_FILE].map(at_the_top));
    paths.sort();
    paths.dedup();
    let is_there = |own: &FilePath| {
        files.iter().any(|file| file.path == *own)
            || !matches!(repo.locate(own), Err(ReadError::Missing))
    };
    paths.retain(|own| !is_listed(repo, own) && is_there(own));
    let questions: Vec<&Path> = paths.iter().map(AsRef::as_ref).collect();
    let answers = repo.are_ignored(&questions);
    let ignored = paths.iter().zip(answers).filter(|(_, own)| *own);
    let ignored: Vec<_> = ignored.map(|(path, _)| path.to_string()).collect();
    if ignored.is_empty() {
        return false;
    }
    let them = if ignored.len() == 1 { "it" } else { "them" };
    notes.steps.push(format!(
        "Git ignores {}, so nobody else gets {them}. Correct the .gitignore, or add {them} with \
         `git add --force`.",
        ignored.join(", ")
    ));
    true
}

/// Says what to do if Claude Code does not load the block with its own instructions.
fn explain_claude_file(after: &View, notes: &mut Notes) -> Result<(), String> {
    let repo = &after.repo;
    let Ok(agents) = repo.locate(AGENTS_FILE) else {
        return Ok(());
    };
    let mut imports = Imports::new(repo);
    // The first that does not load the block, and whether only one person has it.
    let mut first = None;
    // Those that everybody has come first, and then the others do not matter.
    for name in [CLAUDE_FILE, CLAUDE_FILE_IN_FOLDER, PERSONAL_CLAUDE_FILE] {
        let path = at_the_top(name);
        let is_personal = match name {
            CLAUDE_FILE => false,
            CLAUDE_FILE_IN_FOLDER => !is_listed(repo, &path),
            _ => true,
        };
        if is_personal && matches!(first, Some((_, _, false))) {
            continue;
        }
        let real = match repo.locate(name) {
            Ok(real) => real,
            Err(ReadError::Missing) => continue,
            Err(error) => {
                let (reason, next_step) = error.explain();
                notes.steps.push(format!(
                    "{name} cannot be read: {reason}. So Claude Code may not see the block in \
                     {AGENTS_FILE}. {next_step}"
                ));
                return Ok(());
            }
        };
        let is_loaded = real == agents
            || imports
                .follow(&path)
                .is_ok_and(|own| own.files.iter().any(|(path, _)| *path == agents));
        if is_loaded {
            return Ok(());
        }
        first.get_or_insert((name, real, is_personal));
    }
    let Some((name, real, is_personal)) = first else {
        return Ok(());
    };
    let line = if name == CLAUDE_FILE_IN_FOLDER {
        format!("@../{AGENTS_FILE}")
    } else {
        IMPORT.to_owned()
    };
    if is_personal {
        let mut step = format!(
            "For whoever has {name}, Claude Code reads that, and then no {AGENTS_FILE} by itself, \
             so it does not see the block. To have it read the one at the top, add this line to \
             {name}, outside of code:\n\n     {line}\n"
        );
        if let Some(other) = find_other_agents_file(repo) {
            let _ = write!(
                step,
                "\n   It then still does not read any other, such as {other}. It reads all of them if \
                 that person sets Project instructions to `claude-md-and-agents-md` in its \
                 `/config`.\n"
            );
        }
        notes.steps.push(step);
        return Ok(());
    }
    let mut step = format!(
        "Claude Code reads {name}, and then no {AGENTS_FILE} that this does not import, so it does \
         not see the block. Add this line to {name}, outside of code:\n\n     {line}\n"
    );

    // Somebody may put blank lines around it.
    let mut text = format!("{line}\n\n\n\n").into_bytes();
    text.extend(repo.read(&real).unwrap_or_default());
    let now = sizes(repo)?;
    let was_over = |path: &FilePath| {
        let mut known = now.iter().filter(|own| own.path == *path);
        known.any(|own| own.is_over() && !own.is_excused())
    };
    let later = sizes(&repo.with([(&real, text.as_slice())]))?;
    let over = later
        .iter()
        .filter(|own| own.is_over() && !own.is_excused());
    let over: Vec<_> = over.filter(|own| !was_over(&own.path)).collect();
    if !over.is_empty() {
        let _ = write!(
            step,
            "\n   With it, {}, more than allowed. Shorten what is loaded. Or, if a person agrees \
             that it may stay so long, put this below `[files]` in {BASELINE_FILE}, in the place of \
             any line for the same file:\n",
            list_in_words(&over, |own| format!(
                "{} has {}",
                own.path,
                count(own.tokens, "token")
            ))
        );
        for own in over {
            let _ = write!(step, "\n     {}", line_for(&own.path, own.tokens));
        }
        step.push('\n');
    }
    notes.steps.push(step);
    Ok(())
}

/// Names what `check` fails on, none of which `init` hides, and anything else that it finds
/// now and did not find before.
fn explain_errors(after: &Report, before: &Report, notes: &mut Notes) {
    let indent = |found: &Findings| found.to_string().trim_end().replace('\n', "\n     ");
    let mut errors = Findings::default();
    let all = after.findings();
    let own = all.filter(|own| own.severity() == Severity::Error);
    own.for_each(|own| errors.add(own.clone()));
    if errors.count(Severity::Error) > 0 {
        notes.steps.push(format!(
            "Correct this, on which `loadline check` fails. It is no new problem, and `init` never \
             hides one:\n\n     {}\n",
            indent(&errors)
        ));
    }
    let mut others = Findings::default();
    let new = after.since(before, None).into_iter();
    let new: Vec<_> = new
        .filter(|own| own.severity() != Severity::Error)
        .collect();
    new.iter().for_each(|&own| others.add(own.clone()));
    if !new.is_empty() {
        notes.steps.push(format!(
            "Look at this, which `loadline check` did not find before, and which fails only with \
             `--strict`:\n\n     {}\n",
            indent(&others)
        ));
    }
}

fn name_files(files: &[NewFile]) -> String {
    let mut names: Vec<_> = files.iter().map(|own| own.path.to_string()).collect();
    names.sort();
    let last = names.pop().unwrap_or_default();
    if names.is_empty() {
        last
    } else {
        format!("{} and {last}", names.join(", "))
    }
}

fn describe(repo: &Repo, files: &[NewFile], notes: &Notes) -> String {
    let mut steps = notes.steps.clone();
    let mut text = if files.is_empty() {
        "Loadline is set up here already, and there was nothing to write.".to_owned()
    } else {
        "Loadline is set up here:".to_owned()
    };
    for own in &notes.done {
        let _ = write!(text, "\n- {own}");
    }
    if files.is_empty() && steps.is_empty() {
        return text;
    }
    steps.push(match files.len() {
        0 => "Run `loadline check`.".to_owned(),
        _ => format!("Run `loadline check`, and commit {}.", name_files(files)),
    });
    text.push_str("\n\nWhat to do next");
    if repo.is_seen_from_below() {
        text.push_str(", from the top of the repository");
    }
    text.push(':');
    for (index, step) in steps.iter().enumerate() {
        let _ = write!(text, "\n{}. {step}", index + 1);
    }
    if !files.is_empty() {
        text.push_str(
            "\n\nIf you use Loadline as an extension of gh, this makes `git loadline` a shorter \
             name for `gh loadline`, on this machine only:\n\n     git config --global \
             alias.loadline '!gh loadline'",
        );
    }
    text
}
