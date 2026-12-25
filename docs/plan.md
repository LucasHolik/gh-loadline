# Plan: phase 3, adoption

Goal of the phase: an existing repository can start using Loadline without failing on its first day, and without rewriting its history by hand. `init` sets it up, a baseline accepts the files that are already too long, a hook runs the check, and `import` splits existing logs into records. Ships as v0.3.0.

[spec.md](spec.md) sections "Commands" and "Limits" have the format. Everything that writes goes through `Repo::write`, and says afterwards what `check` finds that it did not before (D-033). Output rules are those of phase 2: findings are `Finding`s, JSON goes through `json::document`, and text from the repository through `text::printable`.

Tests with a time bound must leave room for the Intel macOS runner (B-002).

## Part 1: the baseline

**Status**: done, in two attempts. `loadline-baseline.toml`, `loadline baseline`, the kinds `file-over-baseline`, `baseline-not-needed`, `baseline-file-gone` and `baseline-ignored`, and `baseline` in the JSON of `files`. D-038 and E-127 to E-133 have the rules. Creating the file and adding entries through code is left to parts 3 and 4.

## Part 2: `import`, the preview

**Status**: done, in three attempts. `loadline import <file> [--status <status>]` and `src/logs.rs`. D-039 and E-134 to E-139 have the rules.

## Part 3: `import --write`

**Status**: in progress, on branch `phase-3-part3-write`, attempt 3 of 3, in its third review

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

- **Left over from the reviews of part 1**, all about messages of `check`: a renamed file that also grew a little should still be named by the warning about its old entry (E-127), the error for a renamed file should point to that warning, an entry file should not be offered as the new name of another kind of file or the reverse, and missing imports in nested repositories should be looked up only if there is a baseline.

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
