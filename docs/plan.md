# Plan: phase 4, use it on itself

Goal of the phase: this repository keeps its own decisions, bugs and edge cases as records, its AGENTS.md is shorter because Loadline's block replaces the rules that it covers, and what that teaches is fixed. Ships as v0.4.0. Then the success criteria at the end of [spec.md](spec.md) are assessed honestly.

Use the released `loadline` as a stranger would: `init`, `import`, and the steps that they print, to the letter. Whatever is confusing, slow or wrong on the way is a finding. Record it in the log or as a record, whichever exists at that moment.

Most parts of phase 3 needed three attempts. Keep parts small, and write acceptance criteria as a finite list that a reviewer can tick off.

Parts 1 and 2 are mostly documentation, which the overseer edits, but the tests that read these logs are code and go through the loop in AGENTS.md section 4.

## Part 1: the logs become records

**Status**: todo

**Goal**: `docs/decisions.md`, `docs/bugs.md` and `docs/edge_cases.md` are folders of records, and `check --strict` passes with a `[records]` table.

**Changes**

- Import the three logs, and delete them afterwards. 0.3.0 reads 45 decisions, 7 bugs and 178 edge cases, and a reviewer got from there to a passing `check` in a clone. The edge cases have no status, because their headings are topics. Give each one from its last words: `handled`, or `open` for what may still be done, or `accepted` for what stays as it is (D-035). `--status` gives one status for all, so correct the others by hand or with a script that is not committed.
- The headings of `edge_cases.md`, such as "Reading files", are in no record. Decide whether they are worth a field or `paths`, and record why.
- `AGENTS.md` section 5, `ARCHITECTURE.md`, `README.md` and `docs/plan.md` name the three files. Correct each.
- Links from other documents into the logs, which `check` lists.

**Tests**: these read the three logs and have to use a copy of the text as a fixture, or records instead: `the_logs_of_this_repository_*` in `tests/import.rs` and `tests/import_write.rs`, and whatever `grep -rn "docs/decisions\|docs/bugs\|docs/edge_cases" tests` shows. They must guard as much as before.

**Acceptance criteria**: `check --strict` passes in CI with the table, no text of an entry is lost (compare by script), and `loadline status` shows sensible numbers.

**Existing tests affected**: those above, with a decision that says why.

## Part 2: context for whoever changes the code, and shorter rules

**Status**: todo

**Goal**: `loadline context src/repo.rs` gives an agent what it needs before a change, and AGENTS.md gets shorter.

**Changes**

- `paths` for every open and active record that is about certain files. `loadline status` counts those without. Look at what `context` prints for each file in `src/`: too much is as bad as too little. Decisions that no longer guide anybody can be superseded or withdrawn.
- `loadline init` writes the block in AGENTS.md. Remove the rules that it covers from sections 0, 4 and 5, and keep what is only ours. Note the size before and after.
- The briefs in section 4 tell implementers and reviewers to run `loadline context` on the files of their part, instead of naming decisions by hand.

**Tests**: none new, but `check` must pass, and one part of this phase must be built with these rules by a subagent that is not reminded of `context`. Note whether it ran it, and whether it found something that the brief did not name.

**Acceptance criteria**: AGENTS.md is shorter than it was, and the notes above are written down for part 4.

**Existing tests affected**: none expected.

## Part 3: fix what that taught us

**Status**: todo

**Goal**: the faults found in parts 1 and 2 are fixed, with those edge cases that turned out to matter.

**Changes**: to be listed after part 2. Candidates that wait already: IDs in code that are only examples (E-124), fields that Loadline does not know (E-112), and an import with a status for each entry. Also `scripts/verify.sh` as root, as in cloud sessions: tests of permissions skip themselves there, so a fault showed only in CI. It should drop the capabilities that let root read and write everything, and say if a test was skipped. Split this part if it is more than one diff, and leave out what nobody needed.

**Tests**: one for each fix, which fails without it.

**Acceptance criteria**: no open bug of medium severity or higher.

**Existing tests affected**: to be listed.

## Part 4: a README for strangers, and release v0.4.0

**Status**: todo

**Goal**: somebody who has never heard of Loadline understands in a minute what it is for and whether it is for them.

**Changes**

- The README starts with the problem, one real example and the three commands to begin with. It shows how to run `loadline check` in CI, and mentions `git commit --no-verify` for the hook. The reference moves to `docs/`, as `docs/json.md` did.
- The success criteria of the specification, assessed honestly in `docs/completed_plan.md`: what was measured, what was not, and what is not true.
- Version 0.4.0, with `docs/releases/v0.4.0.md`. Run the benchmarks first.

**Tests**: a fresh subagent that has only the README sets up a repository, and reports where it had to guess.

**Acceptance criteria**: the definition of done in [rough_plan.md](rough_plan.md). v1.0.0 waits until the user has used Loadline in another repository.

**Existing tests affected**: none expected.
