//! What a check found, as text for people and agents, or as JSON for programs.

use std::collections::HashMap;
use std::fmt;

use crate::json::{Fields, Value};
use crate::text::thousands;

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

    fn to_json(&self) -> Value {
        let (severity, kind) = self.kind.describe();
        let mut fields: Fields = vec![("severity", severity.name().into()), ("kind", kind.into())];
        fields.extend(self.path.as_deref().map(|path| ("path", path.into())));
        fields.extend(self.line.map(|line| ("line", Value::Number(line))));
        fields.extend(self.import.as_deref().map(|text| ("import", text.into())));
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

    pub fn count(&self, severity: Severity) -> usize {
        self.of(severity).map(|item| item.findings().len()).sum()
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
            // In the order they were first found, unlike the map.
            let mut kinds_cut = Vec::new();
            for item in self.of(severity) {
                let number = found.entry(item.kind()).or_default();
                *number += 1;
                if *number == MOST_SHOWN + 1 {
                    kinds_cut.push(item.kind());
                }
                if *number > MOST_SHOWN {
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
                writeln!(
                    f,
                    "{name}: {} more of the kind {}. `loadline check --json` shows all of them.",
                    thousands(found[&kind] - MOST_SHOWN),
                    kind.describe().1
                )?;
            }
        }
        Ok(())
    }
}
