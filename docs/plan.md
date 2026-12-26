# Plan: phase 4, use it on itself

Goal of the phase: this repository keeps its own decisions, bugs and edge cases as records, its AGENTS.md is shorter because Loadline's block replaces the rules that it covers, and what that teaches is fixed. Ships as v0.4.0. Then the success criteria at the end of [spec.md](spec.md) are assessed honestly.

Use the released `loadline` as a stranger would: `init`, `import`, and the steps that they print, to the letter. Whatever is confusing, slow or wrong on the way is a finding. Record it in the log or as a record, whichever exists at that moment.

Most parts of phase 3 needed three attempts. Keep parts small, and write acceptance criteria as a finite list that a reviewer can tick off.

Parts 1 to 3 are mostly documentation, which the overseer edits, but the tests that read these logs are code and go through the loop in AGENTS.md section 4.

Until part 4, `check` prints warnings about IDs in `src` and `tests` that are examples. Do not correct those.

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

**Status**: todo

**Goal**: the faults found in parts 1 to 3 are fixed, with those edge cases that turned out to matter.

**Changes**

- IDs in code that are only examples (E-124, E-079). They cause 135 warnings here, 21 of them about superseded records, fill `context` for `src/citations.rs` and `src/records.rs`, and make `new bug` skip `B-008` to `B-010`. Then CI runs `check --strict`.
- `scripts/verify.sh` as root, as in cloud sessions: tests of permissions skip themselves there, so a fault showed only in CI. With `capsh --drop=cap_dac_override,cap_dac_read_search` the whole suite passes and nothing is skipped. Skip messages show only with `--show-output`, which the script needs to report them.
- Found in part 1: `import --status handled` took 178 edge cases, 74 of which were not. The entries said "Not handled, low priority", but only 2 of them were quoted. A script was needed to correct the statuses.
- Found in part 2: `context src/records.rs` lists D-028, the decision that matters most there, instead of printing it, because example IDs count as citations and come before `paths`. It is the only file in `src` where this happens. The warning about a superseded record says to cite the new one, which would break a test, and does not say that there is nothing to do for an example.
- Found in part 2: no command lets a record that exists supersede another. It takes an edit in two files, which `check` then verifies.
- Found in part 3: `new decision` starts as `open`, and the block does not say that one already made needs `--status accepted`. `context --changed` compares with the branch that `origin/HEAD` names, so in a clone of a local checkout it can say that nothing has changed, and no option chooses another branch. `check` does not notice a record whose template was never filled in. A quoted glob given to `context` is taken as a file name.
- B-011, a link to a heading in the same entry.
- Found in part 3: a merge with conflict markers in `docs/plan.md` was committed here, and `check` said nothing. Markers in a document that agents load could be an error.
- The rest is listed after part 3. Candidates: fields that Loadline does not know (E-112), and an import with a status for each entry. Leave out what nobody needed.

Each of these is a diff of its own. Split this part once the list is known.

**Tests**: one for each fix, which fails without it. The first fix is built by a subagent that is not reminded of `context`. Note here whether it ran it, and whether it found something that the brief did not name. Part 6 needs this.

**Acceptance criteria**: `check --strict` passes in CI, and there is no open bug of medium severity or higher.

**Existing tests affected**: to be listed.

## Part 5: a README for strangers

**Status**: todo

**Goal**: somebody who has never heard of Loadline understands in a minute what it is for and whether it is for them.

**Changes**: the README starts with the problem, one real example and the three commands to begin with. It shows how to run `loadline check` in CI, and mentions `git commit --no-verify` for the hook. The reference moves to `docs/`, as `docs/json.md` did.

**Tests**: a fresh subagent that has only the README sets up a repository, and reports where it had to guess.

**Acceptance criteria**: that subagent reaches a passing `check` without a guess that matters, and every claim in the README was tried with the binary.

**Existing tests affected**: none expected.

## Part 6: release v0.4.0

**Status**: todo

**Goal**: 0.4.0 is out, and the success criteria of the specification are assessed honestly.

**Changes**

- The success criteria, in `docs/completed_plan.md`: what was measured, what was not, and what is not true.
- Version 0.4.0, with `docs/releases/v0.4.0.md`. Run the benchmarks first.

**Tests**: the whole suite and the benchmarks.

**Acceptance criteria**: the definition of done in [rough_plan.md](rough_plan.md), and `after-release.yml` is green. v1.0.0 waits until the user has used Loadline in another repository.

**Existing tests affected**: none expected.
