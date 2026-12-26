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

**Status**: done, in three attempts. The first two reviews found new errors from files that `init` creates, CLAUDE.local.md that was not looked at, and printed steps of `init` and `import` that contradicted each other. All are fixed. It departs from the text below in one point: no CLAUDE.md where Claude Code would then stop reading another AGENTS.md (D-043)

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

**Status**: done, approved at the third attempt. The second review found two small things: a hostile `package.json` could use up the memory, and the output was wrong about rebases. The first found, and the second attempt fixed, that the output could say that a check runs which does not, that `GIT_CONFIG` in the environment hid a shared folder of hooks, and that no test held the promises of the one function that writes into `.git`

**Goal**: `check` runs before each commit for whoever wants it.

**Changes**

- `init --hook` installs a pre-commit hook. If there is a hook or a hook manager (`core.hooksPath`, Husky, pre-commit, Lefthook), it prints the line to add and changes nothing. `Repo::write` refuses to write into `.git`, so decide how this one exception is kept narrow. The file has to be executable, which `Change::Create` cannot say yet.
- Without Loadline on a machine, the hook prints a notice and lets the commit through. It finds both `loadline` and `gh loadline`.
- It has to work with the shell that Git for Windows brings, in a linked worktree, and where Git sets `GIT_DIR` and `GIT_INDEX_FILE` (D-012, E-019, E-035).
- **It checks the files on disk, not what is staged** (closes the question in E-019). Reading the index would give a second way to measure everything, for the rare commit of half a file. The hook's output says "files on disk", and CI checks what was committed.

**Tests**: real commits with and without Loadline on the PATH, each hook manager, a worktree, and `--dry-run`.

**Acceptance criteria**: a commit goes through exactly when `check` passes on the files on disk, or Loadline is not installed.

**Existing tests affected**: none.

## Part 6a: what real repositories showed

**Status**: on `phase-3-part6a-trial`, built in three attempts. The third review found one form of a status that D-045 listed and the code missed. No log of the trial has it, so it was removed from both instead of being tried a fourth time. The second review found titles such as `D-001. Draft: use X`, and labels such as `Status: Accepted, then dropped`, that nothing named, and approved the rest in substance. The first review found many ways to state a status that nothing named, a step that led to an index instead of the log, and rules without tests. B-006 and B-007 are fixed here too. See D-045 for what was decided

**Goal**: `import` and `init` serve the logs that people really have.

`init` and `import` were tried on 61 public repositories, 32 of them with logs (2026-12-26). `check` passed after every `init`, and the texts of all 555 entries that were compared were right. This is what was not:

**Changes**

- **`--status` hides what an entry says about itself.** An entry with a line such as `Status: Superseded` gets that status, as a date is read from such a line (D-039). It counts before headings and `--status`. If it is no status of the type, such as `Tentative`, the entry gets none from it, and is named with what it says, also if a heading or `--status` gives one. A title that has another status in brackets or capitals, such as `[proposed]` or `OPEN`, never decides, but is named too.
- **Headings** such as `## Fixed bugs`, `## Open issues` and `## Fixed (2026)` give a status: a status, then at most one general noun, and brackets that hold only a number or a date. For any other heading above an entry without a status, the message quotes it and says which words are read, instead of saying that there is none.
- **Other prefixes**, such as `BUG`, `ADR`, `DEC` and `KI`, which most real logs have. The refusal prints lines for a type that fits, as a whole file if there is no `loadline.toml`. `init` names such logs, with the way to import them. An ID with too few digits, such as `KI-1`, gets a way out.
- **Two logs of one type**: after the first import, the steps name the other log that has the IDs that are missing, instead of telling people to correct them.
- **A second import when Git ignores the records** says so, instead of telling people to move them.
- **`paths`**: the steps after an import say that records without them are found only where their ID is cited.

**Tests**: each of these, from shortened copies of the shapes that were found, with made-up text.

**Acceptance criteria**: what looks like another status than an entry gets, in the forms that D-045 lists, is named, and following every printed step ends with a passing `check`.

**Existing tests affected**: those of `import` that quote the changed messages.

## Part 6b: document and release v0.3.0

**Status**: in progress on `phase-3-part6-release`

**Goal**: v0.3.0 is out.

**Changes**

- README, ARCHITECTURE.md, `docs/json.md`, `docs/releases/v0.3.0.md`, the summary in `docs/completed_plan.md`, and version 0.3.0.
- Install to first useful output in under a minute, measured: 0.55 s for the download of the binary and the first `check` (2026-12-26), without finding the page.

**Tests**: the release itself, and `after-release.yml`.

**Acceptance criteria**: the definition of done in [rough_plan.md](rough_plan.md).

**Existing tests affected**: none.
