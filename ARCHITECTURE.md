# Architecture

A map of the code as it is now. [docs/spec.md](docs/spec.md) says where it is going.

Loadline is one Rust crate that builds one binary, `loadline`. It has no library target (D-002).

## Modules

| Module | Responsibility | Interface |
| --- | --- | --- |
| `src/main.rs` | Parses the command line, prints the result as text or JSON, and chooses the exit code: 0 fine, 1 problems found, 2 wrong usage or failure. | none |
| `src/check.rs` | The `check` command. Words what is wrong with the files that have a limit, and writes the last line of the report. | `run(&Repo, &Config, &Records, strict) -> Report`. `Report::passed()`, `to_json()`, and `Display` for the text. |
| `src/context.rs` | The `context` command. Finds which records apply to paths or changed files, why, and in what order. Its child `context/report.rs` writes them as text or JSON and holds the promise that no output is over the limit (D-030). | `find(&Repo, &Records, &Question) -> Result<Context, String>`, then `to_text(limit)` or `to_json(limit)`. `unlinked(&Repo, &Records)`, the records that a question about the whole repository does not lead to |
| `src/show.rs` | The `show` command. Finds records by ID, and explains each ID that leads to none. | `find(&Repo, &Config, &Records, &[String]) -> Shown`, then `is_complete()`, `to_text()`, `to_json()` |
| `src/status.rs` | The `status` command: counts, open records and the files nearest to their limits, on one screen. | `find(&Repo, &Config, &Records) -> Status`, then `to_text()`, `to_json()` |
| `src/new.rs`, `src/renumber.rs` | The commands `new` and `renumber`. Each checks everything that was asked before it writes. | `new::create(&Repo, &Config, &Records, &Request)`, `renumber::renumber(&Repo, &Config, &Records, &Path)`, both `-> Result<Written, String>` |
| `src/next_id.rs` | Chooses an ID that nothing uses, and says why if it is unexpected (D-034). | `find(&Repo, &Records, &RecordType) -> Result<NextId, String>` |
| `src/writing.rs` | Writes for the commands that do so, then looks again and says what `check` finds that it did not before (D-033). | `write(...)`, `read(...)`, `explain_after(...)`, `Written` |
| `src/layout.rs` | How a record looks in every command, as text or JSON. Indents its body, so that it cannot pass for Loadline's own text. | `whole(...)`, `line(record)`, `body(&Repo, record)`, `fields(...)`, `unusable(...)`, `lost(...)`, `explain_git_warnings(&Repo)` |
| `src/measure.rs` | Measures every file with a limit, with what it imports, for `check`, `status` and `baseline`. The one place that decides whether a file has outgrown its entry in the baseline (D-038). | `all(...)`, `limit_for(...)`, `Measured`, with `has_grown()` and `is_excused()` |
| `src/baseline.rs` | What became of each entry of the baseline, for `check`, and the `baseline` command, which lowers and removes entries. | `review(...)`, `lower(...)` |
| `src/findings.rs` | Everything a command finds, as text or JSON. A finding's `Kind` decides its severity and its name in JSON (D-019). The only module that knows how many are shown and in what order. | `Finding::new(kind, message, next_step)` with `in_file`, `on_line` and `about_import`. `Findings::add`, `add_group` for several on one line of text, `count(severity)`, `to_json()` and `Display`. |
| `src/json.rs` | Writes JSON that is safe to print in a terminal (D-020). | `Value`, which displays as JSON, and `document(status, fields)` for the object that a command prints. |
| `src/config.rs` | Reads `loadline.toml`, holds the defaults, and decides which limit applies to a file, with `patterns` (D-017). Also holds the types of record, built in or from the `[records]` table (D-027). The only module that knows the format, with its children: `config/baseline.rs` for `loadline-baseline.toml`, whose text it edits in place, and `config/source.rs` for what both files share. | `Config::load(&Repo)`, `baseline()`, `limit_for(&FilePath) -> Option<Limit>`, `record_types()`, `record_limit()`, `findings()`, `has_file()` |
| `src/records.rs` | Finds every record and validates it. Keeps its fields but not its text, which `Record::body(&Repo)` reads again. Later commands ask it, and never read a record themselves. | `Records::load(&Repo, &Config)`, `all()`, `with_id(id)`, `unreadable()` for those whose ID, title, status or paths cannot be told, `findings()`, `limit_for(&FilePath)`, `tokens(&FilePath)`. `successors(id)` gives what replaced a record, and where that is not known, and `doubtful` files may be records but cannot be told |
| `src/references.rs` | Finds patterns, links and citations that lead nowhere, and words each. Works only with a `[records]` table. | `check(&Repo, &Config, &Records) -> Vec<Finding>` |
| `src/citations.rs` | Finds the IDs that one file cites, and what counts as a citation. | `Citations::new(&Records)`, or `of_doubtful_too` to include IDs of files that may be records, `in_file(&Repo, &FilePath)`, `in_text(&FilePath, &str)`. `places_of(...)` and `in_use(...)` also find those that `check` passes over, for `renumber` and the next ID |
| `src/links.rs` | Finds where a relative link leads, by what Git lists and not by the disk, so that every platform agrees, and suggests a correction. | `Targets::new(&Repo)`, `of_link(document, destination)`, `at(path, ...)`, `explain(&[&Missing])` |
| `src/markdown.rs` | The links and the code in a Markdown text. Hides `pulldown-cmark`. | `Markdown::parse(text)`, `links`, `is_code(place)`, `is_destination(place)` |
| `src/patterns.rs` | Paths and globs, for limits and for records: their mistakes, what they match and which is the most specific (D-017). Hides `globset`. | `check(&str)`, `Patterns::new(patterns)`, `matching(path) -> Vec<(position, Specificity)>` |
| `src/frontmatter.rs` | Splits a file into frontmatter and body, and gives each field with its line and its place in bytes. Hides the YAML parser, whose places count characters and whose errors often mislead (D-026). | `split(&str) -> Option<Document>`, then `Document::fields()` and `body()`. `write(fields, body)` and `replace_text(contents, name, new)` make text for a record, and read it back. |
| `src/entry.rs` | The names of the files that agents load without being asked, and which of them follow imports. | `NAMES`, `COPILOT_FILE`, `loads_imports(path)` |
| `src/imports.rs` | Finds everything an agent loads with an entry file, by following `@path` imports (D-015). Reads each file once per run. | `Imports::new(&Repo)`, `follow(entry) -> Result<Load, ReadError>`. `Load` has the files counted, those not counted and why, those too large to read, and `tokens()`. |
| `src/repeats.rs` | Finds files that are over their limits only because of another file that is too, so that one text gets one error (D-025). | `find(&Repo, &Imports, &[Over])`, which gives for each file the one whose error covers it, if any. |
| `src/repo.rs` | The only module that runs Git or reads the repository's files. Finds the working tree, lists its files, and refuses to read anything outside it. It reads at most 10 MiB of a file. Its `git()` function holds the protections that stop Git running programs named by the repository (E-018). | `Repo::discover()`, `Repo::files() -> &[FilePath]`, `Repo::locate(path) -> Result<FilePath, ReadError>` for the real file after symlinks, `Repo::read(path) -> Result<Vec<u8>, ReadError>`, `Repo::size(path)`, `Repo::git_warnings()`, `Repo::are_ignored(paths)`, `Repo::left_out()` and `Repo::absent()` for files that a sparse checkout left out or that were deleted, `Repo::nested()` for submodules and nested repositories. Four children: `repo/write.rs` has `Repo::write(&[Change])`, the only code that writes to disk, all changes or none. `repo/names.rs` has `Repo::names_in(folder)`, the file names there on disk and in every branch, read from Git's objects. `repo/changed.rs` has `Repo::changed()`, the files changed on this branch and what could not be compared (D-031), and `repo/asked.rs` has `Repo::find_asked(path)`, which turns a path that somebody typed into files. `FilePath` displays as text that is safe to print. |
| `src/tokens.rs` | Estimates tokens the same way on every platform (D-004). | `estimate(&[u8]) -> usize` |
| `src/text.rs` | Makes text from outside safe to print, formats numbers, and finds the word that a typo was meant to be. | `printable(&str)`, `is_unsafe(char)`, `excerpt`, `thousands(usize)`, `nearest` |

`main` opens a `Repo` and loads its `Config` and `Records`, for every command. `check::run` finds the files in `Repo::files` that have a limit. Entry files go through `Imports`, which gives their load. Other files are measured alone. Markdown files without a limit are only looked at to note the very large ones. With a `[records]` table, it also calls `references::check`, which reads every text file up to 10 MiB for citations, and the documents that agents rely on for links. `Imports` reads through `Repo` and measures with `tokens::estimate`.

For `context`, `main` passes the `Repo` and `Records` to `context::find`, which reads only the files asked about, for their citations.

Two rules keep this safe. Files are read and written only through `Repo`, and any text that came from the repository, the file system or Git passes through `text::printable` before it is printed, or through `json`, which escapes the same characters.

## Tests

The files in `tests/` run the built binary. `tests/common/mod.rs` provides `Sandbox`, which makes temporary repositories cut off from the Git settings of whoever runs the tests. Unit tests sit in the modules.

## Workflows

- `ci.yml`: formatting, clippy, the minimum Rust version, tests on Linux, macOS and Windows, Loadline's own check of this repository, and that a new version has release notes, for every PR. By our own rule, all of it must pass before a merge.
- `binaries.yml`: builds and smoke tests the binaries for six platforms (D-022). `release.yml` calls it, and PRs that change how the binaries are built, including every version change, run it as a rehearsal.
- `release.yml`: when a push to main brings a version that crates.io lacks, tests it, builds the binaries, publishes the crate, then creates the tag and the GitHub release (D-010, D-021). `.github/scripts/published-commit.sh` tells it which commit a version came from. The text of the release is `docs/releases/v<version>.md`, read from the released commit, and `.github/scripts/check-release-notes.sh` stops the run before anything is built if it cannot be used (D-036).
- `after-release.yml`: installs a new release on six platforms the way users do. It holds nothing up.
- `macos-arm64.yml`: the tests on Apple Silicon, whenever GitHub has a runner. It holds nothing up (D-023).
