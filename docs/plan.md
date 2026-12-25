# Plan: phase 2, records

Goal of the phase: decisions, bugs and edge cases are one file each, `check` validates them and their links, and `loadline context <path>` hands an agent every record that applies to the code it is about to change, within a fixed size. Ships as v0.2.0.

[spec.md](spec.md) sections "Records" and "Commands" have the format. D-026 settles the parser, and D-027 what counts as a record and when `check` looks at them. Read both first.

Every part keeps the output rules of phase 1. Whatever `check` finds is a `Finding`, so it appears in the text and in `--json` without more work. New JSON goes through `json::document`. Text from the repository is printed only through `text::printable` or `json`. Files are read only through `Repo`.

Tests with a time bound must leave room for the Intel macOS runner, where file system calls take about ten times as long as in a cloud session (B-002). `tens_of_thousands_of_findings_are_reported_quickly` has the least room, at about half its bound.

## Part 1: read and validate records

**Status**: done

**Goal**: `check` knows the records of a repository, and names each one that is malformed.

**Changes**

- New module `src/frontmatter.rs`: splits a file into frontmatter and body, and gives each field with its text, its line and its place in the file. It uses `saphyr-parser` and hides it. Unknown fields are allowed, whatever their shape. The places are there so that part 5 can change one value and leave every other byte alone.
- New module `src/records.rs`: `Records::load(&Repo, &Config)` finds and reads every record once. Each has an ID, title, status, group (open, active or retired), date, paths, supersedes, body and file. Later parts ask this module, and never read a record themselves.
- `src/config.rs`: a `[records]` table, which turns the checks on (D-027). It may have `limit`, and a table for each type that differs from the defaults or is new. A default type keeps what is not given, and a new one needs `prefix` and `folder`. Types are data, not code. Two types with one prefix or one folder are a mistake.

  ```toml
  [records]
  limit = 1500

  [records.decision]
  prefix = "D"
  folder = "docs/decisions"
  open = ["open"]
  active = ["accepted"]
  retired = ["superseded", "withdrawn"]
  ```
- Errors: invalid frontmatter, a missing or repeated `id`, `title` or `status`, a status that the type lacks, a file name that does not start with its ID, two records with one ID, an invalid date, and a record over its limit. That is 1,500 tokens for records only, not for other files in the folder. Any key in `[limits]` that matches the record beats it.
- `supersedes` that names a missing record, leads back to itself, or names a record whose status is not `superseded`, and a `superseded` record that nothing supersedes, are errors. A type without that status cannot use `supersedes`.

**Tests**: E-070 to E-076, each error above with its line, CRLF, a byte order mark, a custom type, and 5,000 records in about a second.

**Acceptance criteria**: tests pass, a repository with no records gives the same output as before, and none without a `[records]` table can get a new error or warning.

**Existing tests affected**: those that list the valid keys of `loadline.toml`, and the two in `tests/config.rs` that use `records` as an unknown key, one of which is `only_a_similar_key_is_suggested`.

## Part 2: links and citations

**Status**: done

**Goal**: `check` finds links and citations that lead nowhere.

**Changes**

- New module `src/citations.rs`: finds IDs in the text of every listed file, as whole words: a configured prefix, a hyphen and three or more digits. It reads each file once, skips binary files and those over 10 MiB, and gives the file and line of each. Part 3 uses it too.
- `check` looks at citations, links and patterns only with a `[records]` table, so that it stays fast and quiet elsewhere. Only prefixes that have at least one record count.
- Errors: a missing record cited in a managed document, and a broken relative link in one. Managed means a record, an entry file or a Markdown file with a limit.
- Warnings: a missing record cited in any other file, code or not, which may be unrelated text (E-079), and code that cites a superseded decision, naming its replacement.
- A pattern in `paths` of an open or active record that matches no file is an error. Patterns follow the rules of `[limits]` (D-017), so move that matching to where both can use it.
- Links: use `pulldown-cmark`, which gives their places. Check only relative links to files, with percent-encoding and without the part after `#`. Leave headings, web addresses and absolute paths alone.

**Tests**: E-077 to E-081, a citation next to punctuation and inside longer words, IDs in code blocks, links with spaces, brackets and headings, links out of the repository, and a broken link in an AGENTS.md without the table, which says nothing. Measure 5,000 files with records.

**Acceptance criteria**: tests pass, and `check` on 5,000 files with 500 records takes about a second.

**Existing tests affected**: none expected.

## Part 3: `context`

**Status**: done

**Goal**: one lookup from a path to every record that applies. This is the centre of Loadline, so give it the most care.

**Changes**

- `loadline context <path>...`: open and active records that apply to files or folders, because a pattern in `paths` matches or the file cites them. For a folder, everything in it counts. A path that does not exist yet is fine, because agents create files.
- Order: open, cited, most specific pattern, newest. Records that fit in `--limit` (4,000 tokens) are printed whole, and the rest are listed by ID, title and file, with how to see them. The list counts towards the limit, and is itself cut if it must be, with a count.
- A cited record that is superseded leads to its replacement.
- `--changed` uses files changed on this branch since it left the default branch, and in the working tree. Work out the default branch without the network, and say which was used. Every Git command starts from `git()` in `src/repo.rs`. Any Git command that compares files on disk can run a filter that the repository's config names, which `git()` does not stop (E-083). D-031 says how each filter is switched off, and why the first plan for it was wrong. Files that were only touched may be listed, which does no harm here.
- A record that is invalid is never left out in silence: it is listed first, with the advice to run `check`.
- `--all` includes retired records. `--json` gives each record with why it applies, within the same limit, and lists those left out.
- If nothing applies, say so and exit with 0.

**Tests**: the order, the limit at its edges, a folder, a missing path, a path outside the repository, running from a subfolder, Windows separators, `--changed` with deleted and renamed files, no commits, on the default branch, detached and in a shallow clone.

**Acceptance criteria**: tests pass, output never goes over the limit, and nothing left out goes unmentioned.

**Existing tests affected**: none.

## Part 4: `show` and `status`

**Status**: in progress. Built, on branch `phase-2-part-4`, in review (attempt 1 of 3)

**Goal**: read records by ID, and see the state of the repository on one screen.

**Changes**

- `loadline show <id>...` prints records whole, in the order asked. An unknown ID is named with the nearest, the others are still printed, and the exit code is 1.
- `loadline status`: open records by ID and title, counts by type and status, and the files nearest or over their limits. Long lists are cut with a count.
- `status` also counts records with no `paths` that nothing cites, because `context` never finds them (E-094).
- `Records` has 17 methods. Look for ways to join some before adding more, for example `may_replace` with `successors`.
- Fix B-003, and test that `context` does not say "Git lists no files" of a folder that a sparse checkout left out (`left_out == 0` in `look_at`).
- Both take `--json`. An invalid record does not stop either, and the output says to run `check`.

**Tests**: several IDs, unknown and duplicate IDs, no records, and many.

**Acceptance criteria**: tests pass, and the README describes both.

**Existing tests affected**: none.

## Part 5: `new` and `renumber`

**Status**: in progress. Built, on branch `phase-2-part-5`, in review (attempt 1 of 3)

**Goal**: agents never have to choose an ID or remember the format. These are the first commands that write.

**Changes**

- `loadline new <type> "<title>"` with `--path`, `--status` and `--supersedes`, as in the specification. It takes the next ID above every record, and every citation in a Markdown file, in the working tree, so that IDs in a log that has not been imported are never given out again (E-082), and above every record in local and remote-tracking branches, without fetching. It prints the path, never overwrites a file, and never writes through a symlink or out of the repository.
- The title is quoted whenever YAML would read it differently (E-070, E-071), and the result is read back before it is written.
- The first status of the open group is the default. With `--supersedes` it is the first of the active group, and a status from another group is refused. `--supersedes` changes only the status of the old record. Every other byte stays. Positions count characters, not bytes (D-026).
- A `--path` that matches nothing yet is allowed, with a warning that `check` will fail until it does.
- `_template.md` in the type's folder replaces the body.
- `loadline renumber <file>` gives a record the next free ID, renames it, and lists citations of the old ID for review. It refuses if no other record has the same ID, because every citation would then lead nowhere.

**Tests**: hostile titles, names that Windows reserves, two branches that take one ID, a template, CRLF records, a folder that is a symlink, and a write that fails half way.

**Acceptance criteria**: tests pass, and `check` passes straight after each command, unless the command said that it would not.

**Existing tests affected**: none.

## Part 6: measure, document and release v0.2.0

**Status**: in progress. Release notes and the status `accepted` for edge cases are built on branch `phase-2-part-6`

**Goal**: v0.2.0 is out.

**Changes**

- Try `context` on this repository's own logs, converted by hand in a temporary copy, and adjust the order and the limit. Record what that shows. A first try read well, but open edge cases marked "no plan to" came before decisions that the file cites.
- Settle the names in the JSON of `context`, because they become public here. Until then they may change.
- The README says in two places that records and `context` are not released yet. Remove that.
- Measure every command on 5,000 files with 500 records.
- Release notes for people. GitHub's generated ones only list pull requests, and cloud sessions may not edit a release. Keep the notes of the next version in a file that `release.yml` passes to `gh release create`, and stop in the `plan` job if they are missing.
- README, ARCHITECTURE.md and the summary in `docs/completed_plan.md`. Set the version to 0.2.0.

**Tests**: the release itself, and `after-release.yml`.

**Acceptance criteria**: the definition of done in [rough_plan.md](rough_plan.md).

**Existing tests affected**: none.
