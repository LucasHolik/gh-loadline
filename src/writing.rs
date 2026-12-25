//! Writes records for the commands that do so, and finds out what that did to the
//! repository, so that no command leaves a new problem behind in silence.

use std::collections::HashMap;

use crate::check::{self, Report};
use crate::config::Config;
use crate::findings::{Finding, Findings, Kind, Severity};
use crate::records::Records;
use crate::repo::{Change, FilePath, ReadError, Repo};
use crate::text::{count, list_in_words};

/// The most IDs that others have too of which each gets a note.
const MOST_TWINS: usize = 10;

/// What a command that writes has to say.
pub struct Written {
    /// For stdout, without the last new line.
    pub output: String,
    /// Lines for stderr that are safe to print, each with its severity.
    pub notes: Vec<String>,
    /// Whether anything on disk is different now.
    pub is_changed: bool,
}

/// A record as it will be once it is written.
pub struct Target<'a> {
    pub id: &'a str,
    pub path: &'a FilePath,
    /// Its path until now, if it had another.
    pub old_path: Option<&'a FilePath>,
}

/// Reads a record to change it. The error is safe to print.
pub fn read(repo: &Repo, path: &FilePath) -> Result<Vec<u8>, String> {
    repo.read(path).map_err(|error| match error {
        // It was there when the records were read.
        ReadError::Missing => format!(
            "{path} is gone, so something else may have renamed or removed it just now. Nothing \
             was changed. Look for it with `git status`."
        ),
        error => {
            let (reason, next_step) = error.explain();
            format!("{path} cannot be read: {reason}. {next_step}")
        }
    })
}

/// Makes all of these changes or none, and returns notes about what is wrong now
/// that was not before: anything new that `check` finds, records that Git ignores,
/// and other files with the same IDs, which somebody else may have written at the
/// same moment. The error is safe to print.
///
/// `targets` are the records that are written, of which only one may have another path
/// than before. `before` is what `check` found until now, and `is_known` says which new
/// findings the caller explains itself.
pub fn write(
    repo: &Repo,
    before: &Report,
    targets: &[Target],
    changes: &[Change],
    is_known: impl Fn(&Finding) -> bool,
) -> Result<Vec<String>, String> {
    repo.write(changes)?;

    // The records are written, so from here on nothing may be an error.
    let (repo, config) = match look_again() {
        Ok(found) => found,
        Err(error) => {
            let written = match targets {
                [only] => format!("{} was", only.path),
                _ => format!("{} were", count(targets.len(), "record")),
            };
            return Ok(vec![cannot_look_again(written, &error)]);
        }
    };
    let records = Records::load(&repo, &config);
    let mut notes = explain_unlisted(&repo, targets);
    let twins = explain_twins(&records, targets);
    let has_twins = !twins.is_empty();
    notes.extend(twins);

    let after = check::run(&repo, &config, &records, false);
    let paths = targets
        .iter()
        .find_map(|own| Some((own.old_path?.exact(), own.path.exact())));
    let renamed = paths.as_ref().map(|(old, new)| (&**old, &**new));
    let mut found = Findings::default();
    let mut is_empty = true;
    for finding in after.since(before, renamed) {
        let is_twin = has_twins && finding.kind() == Kind::RecordDuplicateId;
        if !is_twin && !is_known(finding) {
            found.add(finding.clone());
            is_empty = false;
        }
    }
    if !is_empty {
        notes.push(explain_new(&found));
    }
    Ok(notes)
}

/// Looks at the repository again after a file that is no record was written, and
/// returns notes like those of `write`, given what `check` found until then.
pub fn explain_after(before: &Report, path: &str) -> Option<String> {
    explain_rest_after(before, format!("{path} was"), |_| false)
}

/// The same after several files were written, with a text such as `a.md was` that names
/// them. `before` may be what the caller expects `check` to find now, and `is_known` says
/// which other findings it explains itself.
pub fn explain_rest_after(
    before: &Report,
    written: String,
    is_known: impl Fn(&Finding) -> bool,
) -> Option<String> {
    let (repo, config) = match look_again() {
        Ok(found) => found,
        Err(error) => return Some(cannot_look_again(written, &error)),
    };
    let records = Records::load(&repo, &config);
    let after = check::run(&repo, &config, &records, false);
    let mut new = after.since(before, None);
    new.retain(|own| !is_known(own));
    let mut found = Findings::default();
    new.iter().for_each(|&finding| found.add(finding.clone()));
    (!new.is_empty()).then(|| explain_new(&found))
}

/// The errors that `check` would find now if it looked at records, one on each line,
/// but for those that the caller explains. Nothing if there are none, or if nobody can
/// tell, which `write` says already. Safe to print.
pub fn errors_once_checked(is_known: impl Fn(&Finding) -> bool) -> Option<String> {
    let (repo, config) = look_again().ok()?;
    let config = config.with_records_checked();
    let records = Records::load(&repo, &config);
    let report = check::run(&repo, &config, &records, false);
    let mut found = Findings::default();
    let errors = report.findings();
    let errors = errors.filter(|own| own.severity() == Severity::Error && !is_known(own));
    errors.for_each(|own| found.add(own.clone()));
    let text = found.to_string();
    (!text.is_empty()).then(|| text.trim_end().to_owned())
}

fn explain_new(found: &Findings) -> String {
    format!(
        "warning: this was written, but `loadline check` now finds what it did not find before:\n{}",
        found.to_string().trim_end()
    )
}

fn cannot_look_again(written: String, error: &str) -> String {
    format!(
        "warning: {written} written, but Loadline could not look at the repository again. Run \
         `loadline check`. {error}"
    )
}

fn look_again() -> Result<(Repo, Config), String> {
    let repo = Repo::discover().map_err(|error| error.to_string())?;
    let config = Config::load(&repo).map_err(|error| error.to_string())?;
    Ok((repo, config))
}

/// Says so if no command will see some of these files, because Git does not list them.
fn explain_unlisted(repo: &Repo, targets: &[Target]) -> Vec<String> {
    let paths = targets.iter().map(|own| own.path);
    let unlisted: Vec<_> = paths
        .filter(|path| repo.files().binary_search(path).is_err())
        .collect();
    let paths: Vec<_> = unlisted.iter().map(|own| own.as_ref()).collect();
    let answers = unlisted.iter().zip(repo.are_ignored(&paths));
    let (ignored, others): (Vec<_>, Vec<_>) = answers.partition(|(_, is_ignored)| *is_ignored);
    let name = |paths: &[(&&FilePath, bool)]| {
        let named = list_in_words(paths, |(path, _)| path.to_string());
        let is_one = paths.len() == 1;
        (named, if is_one { "it" } else { "them" }, is_one)
    };
    let mut notes = Vec::new();
    if !ignored.is_empty() {
        let (named, them, is_one) = name(&ignored);
        notes.push(format!(
            "warning: Git ignores {named}, so Loadline will not see {them}, and nobody else will \
             get {them}. Correct the .gitignore, or add the {} with `git add --force`.",
            if is_one { "file" } else { "files" }
        ));
    }
    if !others.is_empty() {
        let (named, them, is_one) = name(&others);
        notes.push(format!(
            "warning: Git does not list {named}, so Loadline will not see {them}. Compare {} \
             folder with what `git status` says.",
            if is_one { "its" } else { "their" }
        ));
    }
    notes
}

/// Names the other files that have the ID of one of these records, whether or not they
/// can be read.
fn explain_twins(records: &Records, targets: &[Target]) -> Vec<String> {
    let mut others: HashMap<&str, Vec<&FilePath>> = HashMap::new();
    for own in records.unreadable().iter().chain(records.doubtful()) {
        if let Some(id) = &own.id {
            others.entry(id).or_default().push(&own.file);
        }
    }
    let notes = targets.iter().filter_map(|target| {
        let usable = records.with_id(target.id).map(|own| &own.file);
        let others = others.get(target.id).into_iter().flatten().copied();
        let files = usable.chain(others);
        let twins: Vec<_> = files.filter(|&file| file != target.path).collect();
        let named = match &twins[..] {
            [] => return None,
            [only] => format!("{only} has"),
            _ => format!("{} have", list_in_words(&twins, |path| path.to_string())),
        };
        Some(format!(
            "warning: {named} the ID {} too, perhaps from another command at the same moment. Run \
             `loadline renumber {}`.",
            target.id, target.path
        ))
    });
    let mut notes: Vec<_> = notes.collect();
    if notes.len() > MOST_TWINS {
        let more = count(notes.split_off(MOST_TWINS).len(), "more ID");
        notes.push(format!(
            "warning: other files have {more} of these records too. `loadline check` names them."
        ));
    }
    notes
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    /// Whoever runs a command that changes a record should not create it.
    #[test]
    fn a_record_that_is_gone_by_now_is_not_to_be_created() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("a.md"), "x").unwrap();
        let repo = Repo::with_files(folder.path(), &["a.md"]);
        let path = FilePath::from_the_top(Path::new("a.md"));
        assert_eq!(read(&repo, &path).unwrap(), b"x");
        std::fs::remove_file(folder.path().join("a.md")).unwrap();
        let error = read(&repo, &path).unwrap_err();
        assert!(error.starts_with("a.md is gone, "), "{error}");
        assert!(!error.contains("Create it"), "{error}");
    }
}
