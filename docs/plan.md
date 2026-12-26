# Plan: phase 3, adoption

Goal of the phase: an existing repository can start using Loadline without failing on its first day, and without rewriting its history by hand. `init` sets it up, a baseline accepts the files that are already too long, a hook runs the check, and `import` splits existing logs into records. Ships as v0.3.0.

[spec.md](spec.md) sections "Commands" and "Limits" have the format. Everything that writes goes through `Repo::write`, and says afterwards what `check` finds that it did not before (D-033). Output rules are those of phase 2: findings are `Finding`s, JSON goes through `json::document`, and text from the repository through `text::printable`.

Tests with a time bound must leave room for the Intel macOS runner (B-002).

## Part 1: the baseline

**Status**: done, in two attempts. `loadline-baseline.toml`, `loadline baseline`, the kinds `file-over-baseline`, `baseline-not-needed`, `baseline-file-gone` and `baseline-ignored`, and `baseline` in the JSON of `files`. D-038 and E-127 to E-133 have the rules. Creating the file and adding entries through code is left to parts 3 and 4.

## Part 2: `import`, the preview

**Status**: done, in three attempts. `loadline import <file> [--status <status>]` and `src/logs.rs`. D-039 and E-134 to E-139 have the rules.

## Part 3: `import --write`

**Status**: done, in three attempts. `src/logs/create.rs` and `src/logs/moved.rs`. D-040 and E-140 to E-145 have the rules. `writing::write` takes several records, and `Baseline::with` adds entries. Without a baseline, the output prints the lines for one by hand, because `init` does not exist yet.

## Part 4a: messages about renamed files, and paths through the alias

**Status**: done, in three attempts. Split from part 4, so that each is one reviewable diff. D-041 and D-042 have the rules. `renumber` could move the entry of the baseline itself (E-127), if somebody needs it.

**Goal**: what the reviews of part 1 left over, and what `init` needs before it can suggest the alias.

**Changes**

- Messages of `check` (E-127): a renamed file that also grew a little is still named by the warning about its old entry, the error for a renamed file points to that warning, an entry file is not offered as the new name of another kind of file or the reverse, and missing imports in nested repositories are looked up only if there is a baseline.
- Paths given to a command through `git config alias.loadline '!gh loadline'` from a subfolder lead where the person meant (E-103). Git runs such an alias from the top, with the subfolder in `GIT_PREFIX`.

**Tests**: each of these, and a real alias run from a subfolder, also in a linked worktree.

**Acceptance criteria**: no file is offered as a new name on weak grounds, and nothing changes for commands that are not run through an alias.

**Existing tests affected**: those that quote the changed messages, and `no_file_is_named_for_two_entries` in `tests/baseline.rs`. It expected a file with another name and a very different size to be offered, which the acceptance criteria now rule out, so one number in it changes. Record why in decisions.md.

## Part 4b: `init`

**Status**: in progress on `phase-3-part4b-init`, which has part 4a merged in: attempt 3 of 3. The first review found new errors from files that `init` creates, CLAUDE.local.md that was not looked at, and an order of `import` and `init` that mattered, all fixed. The second found printed steps that go wrong when followed literally: a log that is not named if its IDs are cited elsewhere first, the line for a CLAUDE.md that is a symlink into another folder, a table that both commands have people add, and files to shorten that `init` accepts. It departs from the text below in one point: no CLAUDE.md where Claude Code would then stop reading another AGENTS.md (D-043)

**Goal**: one command from nothing to a passing `check`.

**Changes**

- `loadline init` writes `loadline.toml` if there is none, one marked block of about ten lines in AGENTS.md, CLAUDE.md with `@AGENTS.md` if there is none, and the baseline. It is safe to run twice, never changes a person's text, and has `--dry-run`, which prints the same report.
- **The baseline is always written, even with no entries**, so that its presence says that `init` ran. One that exists is not written anew, so `init` is no way round a limit. The only entries that a second run may add or raise are for what it wrote itself: the block, by no more than it grew, and a CLAUDE.md that it created. The output says so. D-038 says that no command raises an entry, so this one exception needs a new decision, and new code in `config/baseline.rs`. Records are measured as if the `[records]` table were there, even if it is not written, so that adding it later brings no error about length.
- **The `[records]` table** is written only in a new `loadline.toml`, and only if `check` with it finds no error apart from length. Even a repository without records can fail, for example with a broken link in AGENTS.md. It is not written either if a document cites IDs that no record has, because `check` would pass only until the first record exists (E-082): that is a log to `import` first. In each case, and with a `loadline.toml` that exists, the output says why, and prints the table to add.
- The block tells agents to run `context` before changing code, `check` before committing, `new` to record something, and never to raise a limit without a person's agreement. It is updated between its marks only, and refused with an explanation if a mark is missing or doubled.
- The first draft of the block is measured against the limit of AGENTS.md. If adding it takes the file over, the new baseline has the size with the block, and the output says so.
- Suggests the alias of the specification without setting it.
- `docs/spec.md` is brought up to date: which entries `init` and `import` may add, `--status`, and the table.
- **`import --write`** names `loadline init` where it now prints the lines for a baseline or for a new `loadline.toml` by hand, if that is simpler for the reader. Following its steps must still end with a passing `check`.

**Tests**: an empty repository, one with everything already there, AGENTS.md that is a symlink to CLAUDE.md and the other way round, CRLF, a block that somebody edited, running it twice, a block that has grown between two runs, a file that went over its limit between them, adding the printed table after `init` and `import`, in both orders, with a record over 1,500 tokens, and `--dry-run` that changes nothing.

**Acceptance criteria**: in a repository without a baseline, `check` passes straight after if it had no errors other than length before. With one, `init` causes no new error, and hides none. `import` and `init` can be run in either order.

**Existing tests affected**: `following_every_step_makes_check_pass` in `tests/import_write.rs`, and the others there that expect lines for a baseline or a new `loadline.toml` to write by hand. They must still follow the printed steps to a passing `check`. Record why in decisions.md.

## Part 5: the hook

**Status**: in progress on `phase-3-part5-hook`, which is based on part 4b: attempt 2 of 3. The first review found that the output could say that a check runs which does not, that `GIT_CONFIG` in the environment hid a shared folder of hooks, and that no test held the promises of the one function that writes into `.git`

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
- README: `baseline` and `import` with `--write` are built but not in it yet, because it describes the last release. It says that six commands work, that only `new` and `renumber` write files, and that splitting logs is not done yet, and its exit code 2 names mistakes in `loadline.toml`, but not in `loadline-baseline.toml`.
- ARCHITECTURE.md, `docs/json.md`, `docs/releases/v0.3.0.md`, the summary in `docs/completed_plan.md`, and version 0.3.0.

**Tests**: the release itself, and `after-release.yml`.

**Acceptance criteria**: the definition of done in [rough_plan.md](rough_plan.md).

**Existing tests affected**: none.
