# Plan: phase 3, adoption

Goal of the phase: an existing repository can start using Loadline without failing on its first day, and without rewriting its history by hand. `init` sets it up, a baseline accepts the files that are already too long, a hook runs the check, and `import` splits existing logs into records. Ships as v0.3.0.

[spec.md](spec.md) sections "Commands" and "Limits" have the format. Everything that writes goes through `Repo::write`, and says afterwards what `check` finds that it did not before (D-033). Output rules are those of phase 2: findings are `Finding`s, JSON goes through `json::document`, and text from the repository through `text::printable`.

Tests with a time bound must leave room for the Intel macOS runner (B-002).

## Part 1: the baseline

**Status**: todo

**Goal**: a file that was too long before Loadline came may stay so, but not grow.

**Changes**

- A file `loadline-baseline.toml` next to `loadline.toml`, with the tokens of each file over its limit. Only `config.rs`, or a child of it, knows its format. Decide first whether a table in `loadline.toml` would do instead: a separate file keeps generated numbers away from what people write.
- `check`: a file in the baseline fails only if it is larger than its entry, and is counted in the last line, so that nobody forgets it. An entry that is no longer needed, or whose file is gone, is a warning that names `loadline baseline`. Entry files count with their imports, as everywhere.
- `loadline baseline` lowers entries and removes those that are no longer needed. It never raises or adds one. Raising one means editing the file by hand, which shows up in review.
- `status` shows files in the baseline with both numbers.
- New kinds of finding, and a field in the JSON of `files`, because the ones that exist keep their meaning (D-020).

**Tests**: growing, shrinking and fixed files, a deleted and a renamed one, an import that grows, a mistake in the file with its line, CRLF, and that a repository without the file gives the same output as before.

**Acceptance criteria**: tests pass, and nothing but an edit by hand can raise an entry.

**Existing tests affected**: none expected.

## Part 2: `import`, the preview

**Status**: todo

**Goal**: say exactly which records a Markdown log would become, without writing anything.

**Changes**

- `loadline import <file>`: finds entries in headings, such as `### D-012. Title`, and in lists, such as `- **E-073. Title.**`, each with everything below it until the next. The type comes from the prefix.
- Status from the section heading, such as Open, Closed or Fixed, matched with the statuses of the type. What cannot be matched is listed, never guessed in silence. Try it on this repository's own logs, whose edge cases say "Handled" and "Not handled" in the text.
- IDs and text are kept exactly. Dates only if an entry has one line that is clearly a date.
- The preview lists each record with its ID, title, status and size, then everything that could not be placed, with its lines, and entries whose ID a record has already.
- New module `src/import.rs` for reading logs. Each entry is a value that part 3 writes.

**Tests**: this repository's three logs in a temporary copy, both forms, entries in code blocks, nested lists, repeated IDs, tables, CRLF, a log of 5,000 entries, and a file that is not a log.

**Acceptance criteria**: every line of a log is in exactly one record or in the list of what could not be placed.

**Existing tests affected**: none.

## Part 3: `import --write`

**Status**: todo

**Goal**: the records of the preview, on disk.

**Changes**

- `--write` creates the records with `Repo::write`, all or none. The original is never deleted or changed: the output says what to do with it, because until then its IDs are in two places (E-082).
- Refuses if a record would have an ID that another one has, unless it is the same entry imported before, so that running it twice is safe.
- Links in an entry are relative to the log. In the record they would break, so they are corrected, and each correction is listed.
- Says afterwards what `check` finds, and that a `[records]` table turns the checks on.

**Tests**: running it twice, a failure half way, relative links and images, thousands of records, and that text is the same byte for byte apart from links.

**Acceptance criteria**: tests pass, and `check` passes on this repository's logs after `import --write` and the advice that it prints, in a temporary copy.

**Existing tests affected**: none.

## Part 4: `init`

**Status**: todo

**Goal**: one command from nothing to a passing `check`.

**Changes**

- `loadline init` writes `loadline.toml` if there is none, one marked block of about ten lines in AGENTS.md, CLAUDE.md with `@AGENTS.md` if there is none, and the baseline. It is safe to run twice, never changes a person's text, and has `--dry-run`, which prints the same report.
- The block tells agents to run `context` before changing code, `check` before committing, `new` to record something, and never to raise a limit without a person's agreement. It is updated between its marks only, and refused with an explanation if a mark is missing or doubled.
- The first draft of the block is measured against the limit of AGENTS.md. If adding it takes the file over, the baseline has the new size, and the output says so.
- Suggests the alias of the specification without setting it, and paths work through it from a subfolder (E-103).

**Tests**: an empty repository, one with everything already there, AGENTS.md that is a symlink to CLAUDE.md and the other way round, CRLF, a block that somebody edited, running it twice, and `--dry-run` that changes nothing.

**Acceptance criteria**: `check` passes straight after, in any repository that has no mistakes other than length.

**Existing tests affected**: none.

## Part 5: the hook

**Status**: todo

**Goal**: `check` runs before each commit for whoever wants it.

**Changes**

- `init --hook` installs a pre-commit hook. If there is a hook or a hook manager (`core.hooksPath`, Husky, pre-commit, Lefthook), it prints the line to add and changes nothing. `Repo::write` refuses to write into `.git`, so decide how this one exception is kept narrow.
- Without Loadline on a machine, the hook prints a notice and lets the commit through. It finds both `loadline` and `gh loadline`.
- It has to work with the shell that Git for Windows brings, in a linked worktree, and where Git sets `GIT_DIR` and `GIT_INDEX_FILE` (D-012, E-019, E-035).

**Tests**: real commits with and without Loadline on the PATH, each hook manager, a worktree, and `--dry-run`.

**Acceptance criteria**: a commit that takes AGENTS.md over its limit is stopped, and nothing else is.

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
