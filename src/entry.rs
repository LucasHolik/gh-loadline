//! The files that agents load without being asked.

use std::path::Path;

/// Names of entry files in any folder. Agents load them for work in that folder.
pub const NAMES: [&str; 3] = ["AGENTS.md", "CLAUDE.md", "GEMINI.md"];
/// An entry file that is only read from this one place.
pub const COPILOT_FILE: &str = ".github/copilot-instructions.md";

/// Whether agents load what a file imports along with it. Names must match
/// exactly, as they do for agents on Linux. Copilot's file is left out, because
/// its documentation says nothing about imports.
pub fn loads_imports(path: impl AsRef<Path>) -> bool {
    let name = path.as_ref().file_name();
    name.is_some_and(|name| NAMES.iter().any(|entry| name == *entry))
}
