//! What a check found, as text for people and agents, or as JSON for programs.

use std::collections::HashMap;
use std::fmt;

use crate::json::{Fields, Value};
use crate::text::{count, thousands};

/// How many findings of one kind the text shows (E-039). JSON has them all.
const MOST_SHOWN: usize = 10;

/// How much a finding matters, most first (D-019).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    /// Fails the check.
    Error,
    /// Probably a mistake that somebody can fix. Fails only with `--strict`.
    Warning,
    /// Only information.
    Note,
}

/// What a finding is about. This decides its severity, and the name that JSON
/// gives it, which must stay the same (D-020).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    FileOverLimit,
    FileTooLargeToRead,
    FileUnreadable,
    ImportTooLargeToRead,
    ImportMissing,
    ImportBrokenLink,
    ImportBackslash,
    ImportTooDeep,
    ImportNotAFile,
    ImportUnreadable,
    LimitMatchesNothing,
    LimitOnFolder,
    ConfigIgnored,
    ImportBinary,
    ImportFromHome,
    ImportFromOutside,
    LargeFile,
    GitWarning,
    ImportIgnored,
    RecordNoFrontmatter,
    RecordInvalidFrontmatter,
    RecordMissingField,
    RecordInvalidField,
    RecordWrongName,
    RecordWrongFolder,
    RecordDuplicateId,
    RecordSupersedesMissing,
    RecordSupersedesLoop,
    RecordNotSuperseded,
    RecordSupersededByNone,
    RecordTitleCut,
    RecordNotChecked,
    RecordFolderEmpty,
    PatternMatchesNothing,
    LinkBroken,
    CitationMissingInDocument,
    CitationMissingElsewhere,
    CitationSuperseded,
    CitationsNotChecked,
    FileOverBaseline,
    BaselineNotNeeded,
    BaselineFileGone,
    BaselineIgnored,
    MergeConflict,
    IgnoreMatchesNothing,
}

/// One thing that was found, and what to do about it.
#[derive(Clone, Debug)]
pub struct Finding {
    kind: Kind,
    /// Exactly as given, so not safe to print.
    path: Option<String>,
    line: Option<usize>,
    /// The import that it is about. Not safe to print either.
    import: Option<String>,
    /// The ID of the record that is missing. Not safe to print either.
    record: Option<String>,
    /// Other files that this finding is about too. Not safe to print either.
    also_loaded_by: Vec<String>,
    message: String,
    next_step: String,
}

/// Every finding of a check. Displays as text, one line for each, with the most
/// severe first and otherwise in the order they were added.
#[derive(Default)]
pub struct Findings {
    items: Vec<Item>,
}

enum Item {
    One(Finding),
    /// Findings of one kind that share a line of text.
    Group {
        kind: Kind,
        line: String,
        findings: Vec<Finding>,
    },
}

impl Severity {
    const ALL: [Self; 3] = [Self::Error, Self::Warning, Self::Note];

    fn name(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Note => "note",
        }
    }
}

impl Kind {
    fn describe(self) -> (Severity, &'static str) {
        use Severity::{Error, Note, Warning};
        match self {
            Self::FileOverLimit => (Error, "file-over-limit"),
            Self::FileTooLargeToRead => (Error, "file-too-large-to-read"),
            Self::FileUnreadable => (Error, "file-unreadable"),
            Self::ImportTooLargeToRead => (Error, "import-too-large-to-read"),
            Self::ImportMissing => (Warning, "import-missing"),
            Self::ImportBrokenLink => (Warning, "import-broken-link"),
            Self::ImportBackslash => (Warning, "import-backslash"),
            Self::ImportTooDeep => (Warning, "import-too-deep"),
            Self::ImportNotAFile => (Warning, "import-not-a-file"),
            Self::ImportUnreadable => (Warning, "import-unreadable"),
            Self::LimitMatchesNothing => (Warning, "limit-matches-nothing"),
            Self::LimitOnFolder => (Warning, "limit-on-folder"),
            Self::ConfigIgnored => (Warning, "config-ignored"),
            Self::ImportBinary => (Note, "import-binary"),
            Self::ImportFromHome => (Note, "import-from-home"),
            Self::ImportFromOutside => (Note, "import-from-outside"),
            Self::LargeFile => (Note, "large-file"),
            Self::GitWarning => (Note, "git-warning"),
            Self::ImportIgnored => (Note, "import-ignored"),
            Self::RecordNoFrontmatter => (Error, "record-no-frontmatter"),
            Self::RecordInvalidFrontmatter => (Error, "record-invalid-frontmatter"),
            Self::RecordMissingField => (Error, "record-missing-field"),
            Self::RecordInvalidField => (Error, "record-invalid-field"),
            Self::RecordWrongName => (Error, "record-wrong-name"),
            Self::RecordWrongFolder => (Error, "record-wrong-folder"),
            Self::RecordDuplicateId => (Error, "record-duplicate-id"),
            Self::RecordSupersedesMissing => (Error, "record-supersedes-missing"),
            Self::RecordSupersedesLoop => (Error, "record-supersedes-loop"),
            Self::RecordNotSuperseded => (Error, "record-not-superseded"),
            Self::RecordSupersededByNone => (Error, "record-superseded-by-none"),
            Self::RecordTitleCut => (Warning, "record-title-cut"),
            Self::RecordNotChecked => (Note, "record-not-checked"),
            Self::RecordFolderEmpty => (Note, "record-folder-empty"),
            Self::PatternMatchesNothing => (Error, "pattern-matches-nothing"),
            Self::LinkBroken => (Error, "link-broken"),
            Self::CitationMissingInDocument => (Error, "citation-missing-in-document"),
            Self::CitationMissingElsewhere => (Warning, "citation-missing-elsewhere"),
            Self::CitationSuperseded => (Warning, "citation-superseded"),
            Self::CitationsNotChecked => (Note, "citations-not-checked"),
            Self::FileOverBaseline => (Error, "file-over-baseline"),
            Self::BaselineNotNeeded => (Warning, "baseline-not-needed"),
            Self::BaselineFileGone => (Warning, "baseline-file-gone"),
            Self::BaselineIgnored => (Warning, "baseline-ignored"),
            Self::MergeConflict => (Error, "merge-conflict"),
            Self::IgnoreMatchesNothing => (Warning, "ignore-matches-nothing"),
        }
    }
}

impl Finding {
    /// The message is one or more whole sentences that make sense alone, so it
    /// names the file. It and the next step must be safe to print.
    pub fn new(kind: Kind, message: String, next_step: impl Into<String>) -> Self {
        Self {
            kind,
            path: None,
            line: None,
            import: None,
            record: None,
            also_loaded_by: Vec::new(),
            message,
            next_step: next_step.into(),
        }
    }

    /// Adds the file to change, as its exact path from the top.
    pub fn in_file(mut self, path: impl Into<String>) -> Self {
        self.path = Some(path.into());
        self
    }

    /// Adds the line of the file, counting from 1.
    pub fn on_line(mut self, line: usize) -> Self {
        self.line = Some(line);
        self
    }

    /// Adds the import as it was written, without the `@`.
    pub fn about_import(mut self, import: impl Into<String>) -> Self {
        self.import = Some(import.into());
        self
    }

    /// Adds the ID of the record that is missing, for whoever knows where it is. It is not
    /// in the JSON.
    pub fn about_record(mut self, id: impl Into<String>) -> Self {
        self.record = Some(id.into());
        self
    }

    /// Adds the files that load the same text, so that this finding stands for
    /// one about each of them. The message must name them or give their number.
    pub fn also_loaded_by(mut self, paths: Vec<String>) -> Self {
        self.also_loaded_by = paths;
        self
    }

    /// What is wrong, safe to print.
    pub fn message(&self) -> &str {
        &self.message
    }

    /// What to do about it, safe to print.
    pub fn next_step(&self) -> &str {
        &self.next_step
    }

    pub fn line(&self) -> Option<usize> {
        self.line
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    pub fn severity(&self) -> Severity {
        self.kind.describe().0
    }

    /// The file to change, as its exact path from the top.
    pub fn path(&self) -> Option<&str> {
        self.path.as_deref()
    }

    /// The ID of the record that is missing, if that is what it is about.
    pub fn record(&self) -> Option<&str> {
        self.record.as_deref()
    }

    fn to_json(&self) -> Value {
        let (severity, kind) = self.kind.describe();
        let mut fields: Fields = vec![("severity", severity.name().into()), ("kind", kind.into())];
        fields.extend(self.path.as_deref().map(|path| ("path", path.into())));
        fields.extend(self.line.map(|line| ("line", Value::Number(line))));
        fields.extend(self.import.as_deref().map(|text| ("import", text.into())));
        if !self.also_loaded_by.is_empty() {
            let paths = self.also_loaded_by.iter().map(|path| path.as_str().into());
            fields.push(("also_loaded_by", Value::List(paths.collect())));
        }
        fields.push(("message", self.message.as_str().into()));
        fields.push(("next_step", self.next_step.as_str().into()));
        Value::Object(fields)
    }
}

impl Findings {
    pub fn add(&mut self, finding: Finding) {
        self.items.push(Item::One(finding));
    }

    /// Adds findings of one kind that text shows together as this line, which
    /// must be safe to print. JSON has each of them.
    pub fn add_group(&mut self, kind: Kind, line: String, findings: Vec<Finding>) {
        self.items.push(Item::Group {
            kind,
            line,
            findings,
        });
    }

    /// Every finding, also those that text shows together.
    pub fn all(&self) -> impl Iterator<Item = &Finding> {
        self.items.iter().flat_map(Item::findings)
    }

    pub fn count(&self, severity: Severity) -> usize {
        self.of(severity).map(|item| item.findings().len()).sum()
    }

    /// The errors and warnings here that `before` lacks. One whose message has only
    /// changed, such as a larger size, is not new, and neither is one about a file
    /// that has another path now: `renamed` has both of its paths, the old one first.
    pub fn since<'f>(
        &'f self,
        before: &'f Self,
        renamed: Option<(&'f str, &'f str)>,
    ) -> Vec<&'f Finding> {
        type Key<'f> = (Kind, Option<&'f str>, Option<usize>, Option<&'f str>);
        let all = |findings: &'f Self| {
            let all = findings.all();
            all.filter(|own| own.severity() != Severity::Note)
        };
        let key = |own: &'f Finding| -> Key<'f> {
            (own.kind, own.path(), own.line, own.import.as_deref())
        };
        let mut known: HashMap<Key, Vec<&str>> = HashMap::new();
        for own in all(before) {
            let (kind, path, line, import) = key(own);
            let now = renamed.filter(|(from, _)| path == Some(from));
            let path = now.map(|(_, to)| to).or(path);
            let messages = known.entry((kind, path, line, import)).or_default();
            messages.push(&own.message);
        }
        let mut left = Vec::new();
        for own in all(self) {
            let messages = known.get_mut(&key(own));
            let position =
                |messages: &Vec<&str>| messages.iter().position(|old| *old == own.message);
            match messages.and_then(|messages| Some((position(messages)?, messages))) {
                Some((position, messages)) => drop(messages.swap_remove(position)),
                None => left.push(own),
            }
        }
        let is_new = |own: &&'f Finding| known.get_mut(&key(own)).and_then(Vec::pop).is_none();
        left.into_iter().filter(is_new).collect()
    }

    /// The list of findings, in the order that the text has them.
    pub fn to_json(&self) -> Value {
        let items = Severity::ALL.into_iter().flat_map(|level| self.of(level));
        Value::List(
            items
                .flat_map(Item::findings)
                .map(Finding::to_json)
                .collect(),
        )
    }

    fn of(&self, severity: Severity) -> impl Iterator<Item = &Item> {
        let items = self.items.iter();
        items.filter(move |item| item.kind().describe().0 == severity)
    }
}

impl Item {
    fn kind(&self) -> Kind {
        match self {
            Self::One(finding) => finding.kind,
            Self::Group { kind, .. } => *kind,
        }
    }

    fn findings(&self) -> &[Finding] {
        match self {
            Self::One(finding) => std::slice::from_ref(finding),
            Self::Group { findings, .. } => findings,
        }
    }
}

/// Each line ends with a new line. Where a kind has too many findings to show,
/// a line after the rest of that severity says how many were left out.
impl fmt::Display for Findings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for severity in Severity::ALL {
            let name = severity.name();
            let mut found: HashMap<Kind, usize> = HashMap::new();
            // In the order in which each had one too many to show, unlike the map.
            let mut kinds_cut = Vec::new();
            // The files that only a finding which is not shown would name.
            let mut files_cut: HashMap<Kind, usize> = HashMap::new();
            for item in self.of(severity) {
                let number = found.entry(item.kind()).or_default();
                *number += 1;
                if *number == MOST_SHOWN + 1 {
                    kinds_cut.push(item.kind());
                }
                if *number > MOST_SHOWN {
                    let files = item.findings().iter().map(|cut| cut.also_loaded_by.len());
                    *files_cut.entry(item.kind()).or_default() += files.sum::<usize>();
                    continue;
                }
                match item {
                    Item::One(Finding {
                        message, next_step, ..
                    }) => writeln!(f, "{name}: {message} {next_step}")?,
                    Item::Group { line, .. } => writeln!(f, "{name}: {line}")?,
                }
            }
            for kind in kinds_cut {
                let files = match files_cut[&kind] {
                    0 => String::new(),
                    files => format!(", which {} load too", count(files, "other file")),
                };
                writeln!(
                    f,
                    "{name}: {} more of the kind {}{files}. `loadline check --json` shows all of \
                     them.",
                    thousands(found[&kind] - MOST_SHOWN),
                    kind.describe().1
                )?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// These names and severities are a public contract (D-020): programs read
    /// the names, and the severities decide what fails. Changing or removing one
    /// breaks them. A new kind does not, but this does not compile without it.
    #[test]
    fn every_kind_keeps_its_severity_and_name() {
        macro_rules! assert_kinds {
            ($($severity:ident $kind:ident $name:literal,)*) => {
                let expected = |kind| match kind {
                    $(Kind::$kind => (Severity::$severity, $name),)*
                };
                for kind in [$(Kind::$kind),*] {
                    assert_eq!(kind.describe(), expected(kind));
                }
            };
        }
        assert_kinds! {
            Error FileOverLimit "file-over-limit",
            Error FileTooLargeToRead "file-too-large-to-read",
            Error FileUnreadable "file-unreadable",
            Error ImportTooLargeToRead "import-too-large-to-read",
            Warning ImportMissing "import-missing",
            Warning ImportBrokenLink "import-broken-link",
            Warning ImportBackslash "import-backslash",
            Warning ImportTooDeep "import-too-deep",
            Warning ImportNotAFile "import-not-a-file",
            Warning ImportUnreadable "import-unreadable",
            Warning LimitMatchesNothing "limit-matches-nothing",
            Warning LimitOnFolder "limit-on-folder",
            Warning ConfigIgnored "config-ignored",
            Note ImportBinary "import-binary",
            Note ImportFromHome "import-from-home",
            Note ImportFromOutside "import-from-outside",
            Note LargeFile "large-file",
            Note GitWarning "git-warning",
            Note ImportIgnored "import-ignored",
            Error RecordNoFrontmatter "record-no-frontmatter",
            Error RecordInvalidFrontmatter "record-invalid-frontmatter",
            Error RecordMissingField "record-missing-field",
            Error RecordInvalidField "record-invalid-field",
            Error RecordWrongName "record-wrong-name",
            Error RecordWrongFolder "record-wrong-folder",
            Error RecordDuplicateId "record-duplicate-id",
            Error RecordSupersedesMissing "record-supersedes-missing",
            Error RecordSupersedesLoop "record-supersedes-loop",
            Error RecordNotSuperseded "record-not-superseded",
            Error RecordSupersededByNone "record-superseded-by-none",
            Warning RecordTitleCut "record-title-cut",
            Note RecordNotChecked "record-not-checked",
            Note RecordFolderEmpty "record-folder-empty",
            Error PatternMatchesNothing "pattern-matches-nothing",
            Error LinkBroken "link-broken",
            Error CitationMissingInDocument "citation-missing-in-document",
            Warning CitationMissingElsewhere "citation-missing-elsewhere",
            Warning CitationSuperseded "citation-superseded",
            Note CitationsNotChecked "citations-not-checked",
            Error FileOverBaseline "file-over-baseline",
            Warning BaselineNotNeeded "baseline-not-needed",
            Warning BaselineFileGone "baseline-file-gone",
            Warning BaselineIgnored "baseline-ignored",
            Error MergeConflict "merge-conflict",
            Warning IgnoreMatchesNothing "ignore-matches-nothing",
        }
        let names = Severity::ALL.map(Severity::name);
        assert_eq!(names, ["error", "warning", "note"]);
    }

    #[test]
    fn only_what_was_not_there_before_is_new() {
        let one = |kind, path: &str, line, message: &str| {
            let found = Finding::new(kind, message.to_owned(), "");
            found.in_file(path).on_line(line)
        };
        let all = |findings: &[Finding]| {
            let mut all = Findings::default();
            findings.iter().cloned().for_each(|own| all.add(own));
            all
        };
        let old = [
            one(Kind::LinkBroken, "a.md", 1, "x"),
            one(Kind::LinkBroken, "a.md", 1, "y"),
            one(Kind::LinkBroken, "b.md", 1, "size 1"),
            one(Kind::LinkBroken, "old.md", 1, "x"),
        ];
        let new = [
            one(Kind::LinkBroken, "a.md", 1, "z"),
            one(Kind::LinkBroken, "a.md", 1, "y"),
            one(Kind::LinkBroken, "a.md", 1, "x"),
            one(Kind::LinkBroken, "a.md", 2, "x"),
            // Only its message or its file has changed.
            one(Kind::LinkBroken, "b.md", 1, "size 2"),
            one(Kind::LinkBroken, "new.md", 1, "x"),
            one(Kind::RecordDuplicateId, "b.md", 1, "x"),
        ];
        let (old, new) = (all(&old), all(&new));
        let since = |old: &Findings, renamed| -> Vec<_> {
            let found = new.since(old, renamed).into_iter();
            found
                .map(|own| (own.path.clone().unwrap(), own.line, own.message.clone()))
                .collect()
        };
        let expected =
            |path: &str, line, message: &str| (path.to_owned(), Some(line), message.to_owned());
        let found = since(&old, Some(("old.md", "new.md")));
        assert_eq!(found.len(), 3, "{found:?}");
        for own in [("a.md", 1, "z"), ("a.md", 2, "x"), ("b.md", 1, "x")] {
            assert!(found.contains(&expected(own.0, own.1, own.2)), "{own:?}");
        }
        assert!(since(&old, None).contains(&expected("new.md", 1, "x")));
        assert_eq!(new.since(&new, None).len(), 0);
    }
}
