# Plan: phase 3, adoption

Goal of the phase: an existing repository can start using Loadline without failing on its first day, and without rewriting its history by hand. `init` sets it up, a baseline accepts the files that are already too long, a hook runs the check, and `import` splits existing logs into records. Ships as v0.3.0.

[spec.md](spec.md) sections "Commands" and "Limits" have the format. Everything that writes goes through `Repo::write`, and says afterwards what `check` finds that it did not before (D-033). Output rules are those of phase 2: findings are `Finding`s, JSON goes through `json::document`, and text from the repository through `text::printable`.

Tests with a time bound must leave room for the Intel macOS runner (B-002).

## Part 1: the baseline

**Status**: in progress, on branch `phase-3-part1-baseline`, attempt 2 of 3, in review again

**Goal**: a file that was too long before Loadline came may stay so, but not grow.

**Changes**

- A file `loadline-baseline.toml` next to `loadline.toml`, with the tokens of each file over its limit. Only `config.rs`, or a child of it, knows its format. A separate file keeps generated numbers away from what people write. It covers records over their limit too.
- `check`: a file in the baseline fails only if it is larger than its entry, and is counted in the last line, so that nobody forgets it. An entry that is no longer needed, or whose file is gone, is a warning that names `loadline baseline`. Without a `[records]` table, records have no limit yet: `check` says nothing about their entries, and `loadline baseline` keeps those that the default limit for records would need. Entry files count with their imports, as everywhere.
- **Files that load each other (D-025)**: each file over its limit has an entry of its own, so CLAUDE.md with `@AGENTS.md` has one next to that of AGENTS.md. If both grow, only AGENTS.md gets an error, as now, unless the text of CLAUDE.md is over the limit by itself. A file without an entry whose import is excused gets its own error, because nothing else reports it. `repeats.rs` decides this, and `measure.rs` has the sizes.
- `loadline baseline` lowers entries and removes those that are no longer needed. It never raises or adds one. Raising one means editing the file by hand, which shows up in review. It keeps the file even with no entries, because `init` relies on it (part 4). It has no `--json`, like the other commands that write.
- `status` shows files in the baseline with both numbers.
- New kinds of finding, and a field in the JSON of `files`, because the ones that exist keep their meaning (D-020).

**Tests**: growing, shrinking and fixed files, a deleted and a renamed one, an import that grows, a mistake in the file with its line, CRLF, and that a repository without the file gives the same output as before.

**Acceptance criteria**: tests pass, and `loadline baseline` can neither raise nor add an entry.

**Existing tests affected**: none expected.

## Part 2: `import`, the preview

**Status**: in progress, on branch `phase-3-part2-import`, attempt 1 of 3

**Goal**: say exactly which records a Markdown log would become, without writing anything.

**Changes**

- `loadline import <file>`: finds entries in headings, such as `### D-012. Title`, and in lists, such as `- **E-073. Title.**`, each with everything below it until the next. The type comes from the prefix.
- **Status**, from the nearest section heading above the entry. A heading that is a status of the type gives that one. `Closed` gives `accepted` for a decision and `fixed` for a bug. Any other heading, such as the topics in this repository's edge cases, gives none.
- `--status <status>` is for the entries that have none, and must be a status of their type. Without it the preview lists them under "no status". Nothing is guessed from the text of an entry.
- `superseded` is kept, but `check` fails until the record that replaced it says so in `supersedes`. The output lists these.
- IDs and text are kept exactly. Dates only if an entry has one line that is clearly a date.
- The preview lists each record with its ID, title, status and size, then everything that could not be placed, with its lines, and entries whose ID a record has already.
- No `--json`: the preview is for a person who runs it once.
- New module `src/logs.rs` for reading logs, so named because `src/imports.rs` is about `@path`. Each entry is a value that part 3 writes. Reuse `markdown.rs` for headings and lists, and `slug` in `new.rs` for file names.

**Tests**: this repository's three logs in a temporary copy, both forms, entries in code blocks, nested lists, repeated IDs, tables, CRLF, a log of 5,000 entries, and a file that is not a log.

**Acceptance criteria**: every line of a log is in exactly one record or in the list of what could not be placed.

**Existing tests affected**: none.

## Part 3: `import --write`

**Status**: todo

**Goal**: the records of the preview, on disk.

**Changes**

- `--write` creates the records with `Repo::write`, all or none. It writes nothing while an entry has no status, and names those entries and `--status`. Text that belongs to no entry does not stop it, and is listed. `writing::write` handles one record today (`Target`), and has to be generalised. The original is never deleted or changed: the output says what to do with it, because until then its IDs are in two places (E-082).
- Refuses if a record would have an ID that another one has, unless it is the same entry imported before, so that running it twice is safe.
- Links in an entry are relative to the log. In the record they would break, so they are corrected, and each correction is listed. `links.rs` finds them.
- Says afterwards what `check` finds, and that a `[records]` table turns the checks on. Records over 1,500 tokens are named with their size. If there is a baseline, `--write` adds an entry for each one that it created, because the text was there before. If there is none, `init` writes one later.

**Tests**: running it twice, a failure half way, relative links and images, thousands of records, and that text is the same byte for byte apart from links.

**Acceptance criteria**: tests pass, and `check` passes with a `[records]` table on this repository's logs after `import --write` (edge cases with `--status handled`) and the advice that it prints, in a temporary copy.

**Existing tests affected**: none.

## Part 4: `init`

**Status**: todo

**Goal**: one command from nothing to a passing `check`.

**Changes**

- `loadline init` writes `loadline.toml` if there is none, one marked block of about ten lines in AGENTS.md, CLAUDE.md with `@AGENTS.md` if there is none, and the baseline. It is safe to run twice, never changes a person's text, and has `--dry-run`, which prints the same report.
- **The baseline is always written, even with no entries**, so that its presence says that `init` ran. One that exists is not written anew, so `init` is no way round a limit. The only entries that a second run may add or raise are for what it wrote itself: the block, by no more than it grew, and a CLAUDE.md that it created. The output says so. Records are measured as if the `[records]` table were there, even if it is not written, so that adding it later brings no error about length.
- **The `[records]` table** is written only in a new `loadline.toml`, and only if `check` with it finds no error apart from length. Even a repository without records can fail, for example with a broken link in AGENTS.md. It is not written either if a document cites IDs that no record has, because `check` would pass only until the first record exists (E-082): that is a log to `import` first. In each case, and with a `loadline.toml` that exists, the output says why, and prints the table to add.
- The block tells agents to run `context` before changing code, `check` before committing, `new` to record something, and never to raise a limit without a person's agreement. It is updated between its marks only, and refused with an explanation if a mark is missing or doubled.
- The first draft of the block is measured against the limit of AGENTS.md. If adding it takes the file over, the new baseline has the size with the block, and the output says so.
- Suggests the alias of the specification without setting it, and paths work through it from a subfolder (E-103).
- `docs/spec.md` is brought up to date: which entries `init` and `import` may add, `--status`, and the table.

**Tests**: an empty repository, one with everything already there, AGENTS.md that is a symlink to CLAUDE.md and the other way round, CRLF, a block that somebody edited, running it twice, a block that has grown between two runs, a file that went over its limit between them, adding the printed table after `init` and `import`, in both orders, with a record over 1,500 tokens, and `--dry-run` that changes nothing.

**Acceptance criteria**: in a repository without a baseline, `check` passes straight after if it had no errors other than length before. With one, `init` causes no new error, and hides none. `import` and `init` can be run in either order.

**Existing tests affected**: none.

## Part 5: the hook

**Status**: todo

**Goal**: `check` runs before each commit for whoever wants it.

**Changes**

- `init --hook` installs a pre-commit hook. If there is a hook or a hook manager (`core.hooksPath`, Husky, pre-commit, Lefthook), it prints the line to add and changes nothing. `Repo::write` refuses to write into `.git`, so decide how this one exception is kept narrow. The file has to be executable, which `Change::Create` cannot say yet.
- Without Loadline on a machine, the hook prints a notice and lets the commit through. It finds both `loadline` and `gh loadline`.
- It has to work with the shell that Git for Windows brings, in a linked worktree, and where Git sets `GIT_DIR` and `GIT_INDEX_FILE` (D-012, E-019, E-035).
- **It checks the files on disk, not what is staged** (closes the question in E-019). Reading the index would give a second way to measure everything, for the rare commit of half a file. The hook's output says "files on disk", and CI checks what was committed.

**Tests**: real commits with and without Loadline on the PATH, each hook manager, a worktree, and `--dry-run`.

**Acceptance criteria**: a commit goes through exactly when `check` passes on the files on disk, or Loadline is not installed.

**Existing tests affected**: none.

## Part 6: try it, document and release v0.3.0

**Status**: todo

**Goal**: v0.3.0 is out.

**Changes**

- Try `init` and `import` on public repositories with long agent files and logs, as for D-024, and fix what that shows.
- Install to first useful output in under a minute, measured.
- README, ARCHITECTURE.md, `docs/json.md`, `docs/releases/v0.3.0.md`, the summary in `docs/completed_plan.md`, and version 0.3.0.

**Tests**: the release itself, and `after-release.yml`.

**Acceptance criteria**: the definition of done in [rough_plan.md](rough_plan.md).

**Existing tests affected**: none.
