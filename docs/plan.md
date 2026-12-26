# Plan: phase 4, use it on itself

Goal of the phase: this repository keeps its own decisions, bugs and edge cases as records, its AGENTS.md is shorter because Loadline's block replaces the rules that it covers, and what that teaches is fixed. Ships as v0.4.0. Then the success criteria at the end of [spec.md](spec.md) are assessed honestly.

Use the released `loadline` as a stranger would: `init`, `import`, and the steps that they print, to the letter. Whatever is confusing, slow or wrong on the way is a finding. Record it in the log or as a record, whichever exists at that moment.

Most parts of phase 3 needed three attempts. Keep parts small, and write acceptance criteria as a finite list that a reviewer can tick off.

Parts 1 to 3 are mostly documentation, which the overseer edits, but the tests that read these logs are code and go through the loop in AGENTS.md section 4.

Before part 1, check that 0.3.0 is on crates.io and the releases page, and that `after-release.yml` was green for it. If not, finish that first.

## Part 1: the logs become records

**Status**: done. The logs are imported and deleted, statuses corrected (D-046), the documents name the folders, and the three tests write the logs again from the records. `status` shows 3 open records: E-112, E-124, and B-011, which the new tests led to. A script found the text of all 230 entries. `import` dropped only the comma or colon between a title and its text, in 15 of them.

**Goal**: `docs/decisions.md`, `docs/bugs.md` and `docs/edge_cases.md` are folders of records, and `check` passes with a `[records]` table.

**Changes**

- Install 0.3.0 with `cargo install loadline --locked --version 0.3.0`. Run `loadline init` and follow its steps. It also adds the block to AGENTS.md and creates `loadline-baseline.toml`. AGENTS.md had 3,163 tokens before that, and 3,383 with the block.
- Import the three logs, and delete each afterwards. 0.3.0 reads 45 decisions, 7 bugs and 178 edge cases. In a trial, following the steps ended with a passing `check`.
- The edge cases have no status, because their headings are topics. Import them with `--status handled`, then correct the others with a script that is not committed. By D-035, an entry that is not handled and says "low priority", "no plan to" or "on purpose" is `accepted`. E-112 and E-124 are `open`. An entry whose main case is handled is `handled`, even if a rest is not. E-033, E-051, E-057, E-064, E-091, E-099, E-101 and E-149 use none of these words, so read them.
- The headings of `edge_cases.md`, such as "Reading files", are in no record. Decide whether they are worth a field or `paths`, and record why.
- `AGENTS.md` names the three files in sections 0 to 5, and section 5 also describes the form of an entry. `docs/spec.md` links to `decisions.md`, which `check` does not report, because that file has no limit. The examples in `README.md` and in the help of `import` are for users, and stay.

**Tests**: three read the logs: `the_logs_of_this_repository_are_understood` in `tests/import.rs`, `the_logs_of_this_repository_become_records` in `tests/import_write.rs`, and `every_entry_makes_a_valid_record` in `src/logs.rs`. Let them write the logs again from the records, import those and compare. Do not commit a copy of the logs: its IDs count as citations, so `status` would no longer count the records that nothing leads to.

**Acceptance criteria**

- `check` passes in CI with the table, and its only warnings are IDs in `src` and `tests` that are examples (114 in the trial). `--strict` follows in part 4.
- A script finds the text of all 230 entries in the records.
- `loadline status` shows 2 open records, or the reason for each other one is noted here.

**Existing tests affected**: those three, with a decision that says why.

## Part 2: `paths` for the records

**Status**: done. Every open and active record has `paths`, and none is about no file. Two decisions no longer guided anybody: D-026 now supersedes D-003, and D-013 supersedes D-008. In the tests those IDs are examples, so `check` has 21 warnings more, for part 4.

**Goal**: `loadline context src/repo.rs` gives an agent what it needs before a change.

**Changes**: `paths` for every open and active record that is about certain files. `loadline status` counts those without. Look at what `context` prints for each file in `src/`: too much is as bad as too little. Decisions that no longer guide anybody can be superseded or withdrawn.

**Tests**: none new.

**Acceptance criteria**

- `status` names no open or active record without `paths` or a citation, except those that are about no file, which are listed here.
- `context` for each file in `src/` prints nothing irrelevant that `paths` caused. What E-124 causes waits for part 4.

**Existing tests affected**: none.

## Part 3: shorter rules

**Status**: done. AGENTS.md had 3,163 tokens before the block, 3,383 with it, and 3,351 after part 1. It now has 3,159, so the rules outside the block went from 3,163 to 2,939 (D-047). What a decision, a bug and an edge case should say moved into a `_template.md` in each folder, which `loadline new` uses.

**Goal**: AGENTS.md gets shorter, because the block replaces the rules that it covers.

**Changes**

- Part 1 added the block. Remove the rules that it covers from sections 0, 4 and 5, and keep what is only ours.
- The briefs in section 4 tell implementers and reviewers to run `loadline context` on the files of their part, instead of naming decisions by hand.

**Tests**: none new.

**Acceptance criteria**: AGENTS.md has fewer than 3,163 tokens with the block, and `check` passes. The size before and after is noted here for part 6.

**Existing tests affected**: none.

## Part 4: fix what that taught us

Five diffs, each with its own review. What parts 1 to 3 found and nobody needs fixed is E-181 to E-184.

### Part 4a: IDs in code that are only examples

**Status**: done. The second attempt was approved. The first had one fault, in `context` for a symlink to a file that Git ignores.

**Goal**: an ID that is only an example in code misleads nobody (E-124, E-079). IDs like that cause 135 warnings here, 21 of them about superseded records, whose advice to cite the new record would break a test. They make `new bug` skip three numbers, and make `context src/records.rs` list D-028 instead of printing it, because citations come before `paths`.

**Changes**

- `ignore_ids_in = ["tests/**"]` under `[records]`, by D-048. Its patterns, their mistakes and the warning for one that matches no file work as in `[limits]`.
- An ID in a file that it matches counts nowhere: `check`, `context`, `status`, `new`, `renumber` and `init` agree. If the path that somebody gives `context` is such a file, one line says that its IDs were ignored.
- The two warnings about code say what to do about an example.
- Here: `loadline.toml` names the tests, unit tests with example IDs move to `src/<module>/tests.rs`, and CI runs `check --strict`.
- The README, `docs/spec.md` and `ARCHITECTURE.md` describe it.

**Tests**: one for each effect. As an exception to AGENTS.md section 4, the brief does not mention `context`, to see whether the block alone is enough. Note here whether it ran it, and whether it found something that the brief did not name. Part 6 needs this.

**Result of the trial**: it ran `context` before its first change of behaviour, on four files, because the block and AGENTS.md section 10 say so. It had also read this note, so the trial was not clean. The output led it to D-029, D-034 and D-019, which the brief did not name and which shaped the work. It was mostly noise, 35 records, because the example IDs were still there. It did not run it for small edits in eight other files, or before moving the tests. At the end, `--changed` gave 148 records for 35 files, too many to use.

**Acceptance criteria**

- `check --strict` passes here and in CI.
- `context src/records.rs` prints D-028 whole.
- `new bug` gives the next ID after B-011 that no file that counts has, without a note that it passed over anything.
- The messages for a superseded and for a missing record in code name `ignore_ids_in`.
- The tests that move are the same, apart from indentation and imports.

**Existing tests affected**: those that quote the two messages.

### Part 4b: what a stranger meets first

**Status**: done. The second attempt was approved. All 86 entries of the old log that say "Not handled" are named, 2 before. AGENTS.md has 3,162 tokens, so whatever comes next there needs room first.

**Goal**: `init` and `import` lead to right records without a script.

**Changes** (D-049)

- `import --status handled` took 178 edge cases, 74 of which were not. The entries said "Not handled, low priority" in the middle of a line, and only 2 of them were quoted. A sentence that begins with "Not" and a word for a status is now quoted wherever it stands in the text, and no such entry hides behind "and 5 more".
- The block says how to record a decision that is already made. AGENTS.md here gets the new block from `init`, and the overseer makes room for it.

**Tests**: one for each.

**Acceptance criteria**

- `loadline import <the old log> --status handled`, with the log from `git show 2472db0:docs/edge_cases.md`, names every entry that has "Not handled" outside code and gets `handled`.
- The output for that log can still be read: what says the same is on one line.
- The command for a decision in the block works when it is pasted, in a repository with the built-in types.
- The block is not longer than before by more than 60 characters, and AGENTS.md stays below 3,163 tokens.

**Existing tests affected**: none.

### Part 4c: small faults

**Status**: done. The second attempt was approved. In the first, HTML in the log could take the name of a heading, so that a link led elsewhere without a word.

**Goal**: B-011 is fixed, and `check` notices conflict markers.

**Changes** (D-050)

- A link such as `[own](#context)` to a heading in the same entry leads to that heading in the record after `import`. Headings are numbered as GitHub does it: with two `Context` in a log, `#context-1` is the second. If it is in the same entry, the link becomes `#context`. A link to a heading of another entry leads to the log and is listed, as now.
- A merge with conflict markers in `docs/plan.md` was committed in part 3, and `check` said nothing. Markers in an entry file, a record or a document with a limit are now an error, one for each file, with the line of the first. It needs no `loadline.toml`. Markers between fences in Markdown do not count, and neither does a line of `=======` alone, which underlines a heading.

**Tests**: one for each.

**Acceptance criteria**

- Both tests fail without the fix.
- `check` fails on a file as Git leaves it after a real conflict, with the default style and with `diff3` and `zdiff3`, also with CRLF.
- If the markers are in the frontmatter of a record, the error says that it is a conflict.
- What the message says to do leads to a passing `check`.
- `docs/json.md` has the new kind.

**Existing tests affected**: `a_file_with_a_merge_conflict_is_listed_once` (D-050).

### Part 4d: tests of permissions in cloud sessions

**Status**: in review. The script uses `setpriv`, which comes with util-linux, and drops the capabilities only for the test binaries. Where it cannot, it lists the tests that skipped themselves. That led to B-013.

**Goal**: `scripts/verify.sh` runs them as root too, so that a fault does not show only in CI.

**Changes**: as root, those tests skip themselves. Without the capabilities `dac_override` and `dac_read_search` the whole suite passes and nothing is skipped. Skip messages show only with `--show-output`, which the script needs to report them.

**Tests**: run it as root and as a user. **Acceptance criteria**: the script says how many tests skipped themselves, which is none here. **Existing tests affected**: `an_extension_that_cannot_run_stops_the_commit_too` and `a_commit_goes_through_exactly_when_the_check_passes` skip more of themselves, only where Loadline is installed for everybody (B-013).

E-112, fields that Loadline does not know, is now `accepted`: nobody missed them. No bug is open.

### Part 4e: what a clean trial showed

**Status**: in review.

**Goal**: agents read what `context` prints before they write a change.

**Changes**: a trial in repositories of its own, with 63 runs (D-052). Every agent that had the block tried to run `context` without being told, and 35 of 36 got its output, but mostly too late to learn from it, and none needed it. The first line of the block now says to read it before writing a change.

**Tests**: one for that line. **Acceptance criteria**: `init` replaces the old block, and a second one has nothing to write. AGENTS.md stays below 3,163 tokens. **Existing tests affected**: none.

## Part 5: a README for strangers

**Status**: in review (D-051). Agents with only the README reached a passing `check`. The workflow for CI ran on GitHub.

**Goal**: somebody who has never heard of Loadline understands in a minute what it is for and whether it is for them.

**Changes**: the README starts with the problem, one real example and the three commands to begin with. It shows how to run `loadline check` in CI, and mentions `git commit --no-verify` for the hook. The reference moves to `docs/`, as `docs/json.md` did.

**Tests**: a fresh subagent that has only the README sets up a repository, and reports where it had to guess.

**Acceptance criteria**: that subagent reaches a passing `check` without a guess that matters, and every claim in the README was tried with the binary.

**Existing tests affected**: none.

## Part 6: release v0.4.0

**Status**: todo

**Goal**: 0.4.0 is out, and the success criteria of the specification are assessed honestly.

**Changes**

- The success criteria, in `docs/completed_plan.md`: what was measured, what was not, and what is not true.
- For the second criterion, that agents run `context` without being reminded: the trial in part 4a was not clean, and `context --changed` was too long to be of use there. A clean one needs another repository, where nothing but the block mentions it.
- Version 0.4.0, with `docs/releases/v0.4.0.md`. Run the benchmarks first.
- What the notes must say: a `loadline.toml` with `ignore_ids_in` stops 0.3.0 with an error, `check` can now fail on conflict markers without any config, and `loadline init` brings the new text of the block.

**Tests**: the whole suite and the benchmarks.

**Acceptance criteria**: the definition of done in [rough_plan.md](rough_plan.md), and `after-release.yml` is green. v1.0.0 waits until the user has used Loadline in another repository.

**Existing tests affected**: none expected.
