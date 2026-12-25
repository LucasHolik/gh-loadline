//! Writes a record for the commands that do so, and finds out what that did to the
//! repository, so that no command leaves a new problem behind in silence.

use std::fmt;

use crate::check::{self, Report};
use crate::config::Config;
use crate::findings::{Finding, Findings, Kind};
use crate::records::Records;
use crate::repo::{Change, FilePath, ReadError, Repo};
use crate::text::list_in_words;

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
/// that was not before: anything new that `check` finds, a record that Git ignores,
/// and another file with the same ID, which somebody else may have written at the
/// same moment. The error is safe to print.
///
/// `before` is what `check` found until now, and `is_known` says which new findings
/// the caller explains itself.
pub fn write(
    repo: &Repo,
    before: &Report,
    target: &Target,
    changes: &[Change],
    is_known: impl Fn(&Finding) -> bool,
) -> Result<Vec<String>, String> {
    repo.write(changes)?;

    // The record is written, so from here on nothing may be an error.
    let (repo, config) = match look_again() {
        Ok(found) => found,
        Err(error) => return Ok(vec![cannot_look_again(target.path, &error)]),
    };
    let records = Records::load(&repo, &config);
    let mut notes = Vec::new();
    notes.extend(explain_unlisted(&repo, target.path));
    let twins = files_with(&records, target);
    if !twins.is_empty() {
        notes.push(format!(
            "warning: {} the ID {} too, perhaps from another command at the same moment. Run \
             `loadline renumber {}`.",
            if twins.len() == 1 {
                format!("{} has", twins[0])
            } else {
                let named = list_in_words(&twins, |path| path.to_string());
                format!("{named} have")
            },
            target.id,
            target.path
        ));
    }

    let after = check::run(&repo, &config, &records, false);
    let new_path = target.path.exact();
    let old_path = target.old_path.map(FilePath::exact);
    let renamed = old_path.as_deref().map(|old| (old, &*new_path));
    let mut found = Findings::default();
    let mut is_empty = true;
    for finding in after.since(before, renamed) {
        let is_twin = !twins.is_empty() && finding.kind() == Kind::RecordDuplicateId;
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
    let (repo, config) = match look_again() {
        Ok(found) => found,
        Err(error) => return Some(cannot_look_again(path, &error)),
    };
    let records = Records::load(&repo, &config);
    let after = check::run(&repo, &config, &records, false);
    let new = after.since(before, None);
    let mut found = Findings::default();
    new.iter().for_each(|&finding| found.add(finding.clone()));
    (!new.is_empty()).then(|| explain_new(&found))
}

fn explain_new(found: &Findings) -> String {
    format!(
        "warning: this was written, but `loadline check` now finds what it did not find before:\n{}",
        found.to_string().trim_end()
    )
}

fn cannot_look_again(written: impl fmt::Display, error: &str) -> String {
    format!(
        "warning: {written} was written, but Loadline could not look at the repository again. Run \
         `loadline check`. {error}"
    )
}

fn look_again() -> Result<(Repo, Config), String> {
    let repo = Repo::discover().map_err(|error| error.to_string())?;
    let config = Config::load(&repo).map_err(|error| error.to_string())?;
    Ok((repo, config))
}

/// Says so if no command will see a file, because Git does not list it.
fn explain_unlisted(repo: &Repo, path: &FilePath) -> Option<String> {
    if repo.files().binary_search(path).is_ok() {
        return None;
    }
    let is_ignored = repo.are_ignored(&[path.as_ref()]) == [true];
    Some(if is_ignored {
        format!(
            "warning: Git ignores {path}, so Loadline will not see it, and nobody else will get \
             it. Correct the .gitignore, or add the file with `git add --force`."
        )
    } else {
        format!(
            "warning: Git does not list {path}, so Loadline will not see it. Compare its folder \
             with what `git status` says."
        )
    })
}

/// The other files that have the ID of a record, whether or not they can be read.
fn files_with<'r>(records: &'r Records, target: &Target) -> Vec<&'r FilePath> {
    let unreadable = records.unreadable().iter().chain(records.doubtful());
    let unreadable = unreadable.filter(|own| own.id.as_deref() == Some(target.id));
    let usable = records.with_id(target.id).map(|own| &own.file);
    let files = usable.chain(unreadable.map(|own| &own.file));
    files.filter(|&file| file != target.path).collect()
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
