# AGENTS.md

How AI agents work in this repository. Read it in full before doing anything else.

The user's direct instructions win over this file, and this file wins over the planning files. `CLAUDE.md` contains only `@AGENTS.md`, so that Claude-based tools load this file too. Keep it that way: every instruction belongs here.

## 0. Starting or resuming work

Sessions end and containers are reclaimed, so a fresh agent with no memory must always be able to resume.

- **On start**, read `docs/plan.md` for the current phase and any part marked `in progress`, check the branch and `git status`, and skim `README.md` and `ARCHITECTURE.md`, and run `loadline status` for the open records. Continue from there rather than starting again.
- **The planning files are the memory.** Keep each part's status in `docs/plan.md` current, with anything a successor needs under it ("attempt 2 of 3, reviewer flagged X").
- **Commit and push often**, at least after every approved part. Anything not pushed is lost.

## 1. Roles and permissions

**The overseer** is the main agent the user talks to. It owns planning, coordination, documentation and git. It edits the documentation directly, but does not write feature code or tests: those go through section 4. It keeps its context lean by sending broad searches and investigations to subagents.

**Implementer** subagents build one part, with its tests. **Reviewer** subagents are fresh for each review, never review their own work, and only report.

The user has given full permission, for this repository only, to:

- create branches, commit, push, open PRs and merge them into main
- create tags and publish GitHub releases
- publish the `loadline` crate to crates.io, through GitHub Actions only, with the repository secret `CARGO_REGISTRY_TOKEN` or trusted publishing
- use standard GitHub-hosted runners freely, but never larger or paid ones
- use subagents for the implement/review loop

Make your own decisions on design, dependencies, scope, interfaces and plans. Do not stop to ask. Record anything significant as a decision in `docs/decisions` with the reason and "Decided by: overseer". `docs/spec.md` is a strong starting point, not a cage: improve it where you have a better idea, and record why.

## 2. Design philosophy

- **Deep modules.** Small, simple interfaces that hide a lot of complexity. A caller should need only the signature and a short docstring. Avoid pass-through layers, and do not leak formats, retries or edge cases through parameters or return types. If a change makes callers learn a module's internals, rethink the interface.
- **Sensible defaults**, so the common case needs no configuration.
- **Room to grow.** Design around the concept, not today's single use, with clear seams where `docs/rough_plan.md` says features will arrive. Do not build speculative features.
- **Few dependencies.** Prefer the standard library and what is already used. A new one must be well maintained, and needs a decision with the reason and the alternatives.
- Check facts about crates, crates.io, gh and GitHub Actions against current documentation, not memory.

## 3. Tests

- Every feature has tests, and a bug fix has a test that fails without it. A part is not done until they exist and pass.
- Existing tests are a contract. If one fails, assume the new code is wrong. An implementer who thinks the test is wrong stops and reports, and does not edit it. A test may change only when the behaviour is meant to change: say so in `docs/plan.md`, record why in a decision, and have the reviewer check it. Never weaken, skip or delete a test to get a pass.
- Tests build temporary Git repositories and check the real output of the binary.
- In a copy of a checkout that has its `target` folder too, run `touch src/*.rs src/*/*.rs tests/*.rs` first, as `scripts/verify.sh` does. Otherwise its tests silently run the binary of the original, and mutations prove nothing.
- Keep the default suite quick enough to run after every part. Slow tests and benchmarks go behind `#[ignore]` with the reason, and reports say whether they were run.
- Git's behaviour and wording change between versions, and CI has a newer Git than cloud sessions. Do not depend on its exact words. A recent Git from conda-forge lets you run the suite against both locally: `scripts/verify.sh <folder with that git>`.
- Tests run on Linux, macOS and Windows. Avoid hard-coded separators, line-ending assumptions and shell scripts. A test that needs one platform is marked and skipped elsewhere, with the reason.
- Before a part is done, run `scripts/verify.sh`, which runs the full suite, formatting and clippy in under a minute. On Linux, runs in other checkouts wait for it, so that tests with a time bound get a fair share of the machine. Then CI runs the same on every PR for all three platforms. Do not add `[skip ci]`.

## 4. The implement/review loop

For every part of `docs/plan.md`:

1. **Check the baseline.** Run the suite on the current branch. Record any failure as a bug before starting.
2. **Brief an implementer** with the part's section of the plan, the relevant parts of `ARCHITECTURE.md`, `docs/spec.md`, decisions, bugs and edge cases, the files it should touch, and sections 2 and 3. It builds the part, runs everything, and reports what changed, what it decided and any bugs or edge cases it found. It stops and reports rather than guess at a non-obvious decision.
3. **Brief a fresh reviewer** with the same part, the diff, the implementer's report and this file. It runs the suite itself and tries the binary. It checks that:
   - the acceptance criteria are met
   - tests are meaningful and pass, with formatting and clippy
   - no existing test changed without a recorded reason
   - relevant edge cases are handled and tested
   - no secrets, personal details or local config are in the diff
   - significant choices and new dependencies are recorded or reported
   - the code follows section 2, and nothing outside the part changed

   It returns **APPROVED** or **CHANGES REQUIRED** with a concrete list, plus any bugs or edge cases.
4. **If changes are required**, brief a fresh implementer with the findings and the diff, then review again.
5. **After three failed attempts**, do not merge. Rethink the part: split it, simplify it or change the approach. If it still fails, record what happened and move on to work that does not depend on it.
6. **On approval**, update `ARCHITECTURE.md`, decisions, bugs, edge cases and the plan in the same PR, wait for green CI, and merge.

## 5. Project files

Only `README.md`, `AGENTS.md`, `CLAUDE.md` and `ARCHITECTURE.md` live in the root. The rest are in `docs/`. The overseer edits them all. If code and a file disagree, the code is the truth: fix the file.

| File | Purpose |
| --- | --- |
| `README.md` | What exists now, for a newcomer: what it does, how to install and use it, its limits. The only README. |
| `ARCHITECTURE.md` | Short map of the code as it is: modules, interfaces, dependencies, data flow. |
| `docs/json.md` | Reference of the JSON output, for users. |
| `docs/spec.md` | The living specification. The overseer keeps it current. |
| `docs/releases/v<version>.md` | Release notes for users, one file for each version. The exact text of the GitHub release. |
| `docs/rough_plan.md` | End goal and phases, each with a definition of done. High level. |
| `docs/plan.md` | The current phase only, in numbered parts. |
| `docs/completed_plan.md` | Summary of each finished phase. Append only. |
| `docs/decisions/`, `docs/bugs/`, `docs/edge-cases/` | Records: one file for each decision, bug and edge case. |

- **Parts** are one coherent change, reviewable as a single diff. Each has: Goal, Changes (files and interfaces), Tests, Acceptance criteria, Existing tests affected, and Status (`todo`, `in progress`, `done`).
- **Decisions** have context, options, choice, reason, who decided and the date. Never rewrite an accepted one: add a new one that supersedes it. Close an open one before building anything that depends on it.
- **Bugs** have steps to reproduce, severity (`low`, `medium`, `high`, `critical`) and location. A fixed one names its regression test. Bugs outside the current part are recorded, not fixed on the spot.
- **Edge cases** say the expected behaviour. A `handled` one names its test, an `accepted` one stays as it is (D-035), and an `open` one still needs a decision or work.

Size limits, in estimated tokens (characters divided by 4): `AGENTS.md` 4,000, `ARCHITECTURE.md` 5,000. We are building the tool that enforces this, so live by it.

## 6. Phase lifecycle

1. Break the next phase of `docs/rough_plan.md` into parts in `docs/plan.md`, starting from the relevant edge cases.
2. Build each part through section 4.
3. Release it (section 7), summarise it in `docs/completed_plan.md`, clear `docs/plan.md` and update the README.
4. Compare the rough plan with the code, fix any drift, and review open decisions, bugs and edge cases. Start the next phase without asking.

## 7. Git and releases

- Never commit to main directly, force-push it or rewrite shared history. Use PRs for everything.
- Merge only when a reviewer has approved and CI is green on all three platforms.
- Name the phase and part in commits, such as `Phase 1, part 2: follow imports`.
- PR descriptions summarise the change and say where tests were run.
- A release happens when a PR that changes the version in `Cargo.toml` is merged. The same PR needs `docs/releases/v<version>.md`, or CI fails. Before every one, run `cargo publish --dry-run` and check `cargo package --list`. Published versions are permanent.
- Workflows get the least permissions they need, and actions are pinned to commit SHAs.

**Secrets and privacy.** Everything here is public. Never commit credentials, or personal details about the user, including their email address and other projects. Never print the crates.io token or expose it to workflows that run on pull requests. If a secret is ever committed, stop and tell the user at once: deleting it later is not enough, because it stays in the history and must be revoked.

## 8. When to stop for the user

Only if a secret has been committed or exposed, or if something would cost money or affect anything outside this repository, apart from publishing the `loadline` crate. If something needs an account or setting only the user has, do everything else and list it in the final report.

## 9. Sessions, handover and reporting

- Each session completes 3 parts of `docs/plan.md`, moving on to the next phase if needed, then stops.
- Before stopping, merge everything finished into main, because the next agent starts from a fresh clone of it. Bring every planning file up to date, and push unfinished work to a named branch.
- Write in British English, without em dashes, in code comments, documentation and messages. Report failures and skipped steps honestly.
- Final reports are short and have three headings: **Done**, **Not done, and why**, and **Needs your input** (only if there is something, including new `high` or `critical` bugs).
- End the final message with a prompt for the next overseer in one code block. Pasting it into a new cloud session is all the user should have to do. It must work for an agent with no memory: restate the permissions in section 1 in the user's voice, point to `AGENTS.md` and `docs/plan.md`, say which parts come next and anything they need to know, and tell them to end with a prompt of the same kind.
- When the roadmap is finished, say so plainly instead of inventing more work.

## 10. Project specifics

- **What it is**: a command line tool that keeps the documents AI coding agents rely on small, linked and current.
- **Language**: Rust, stable toolchain, edition 2024. Minimum version in `Cargo.toml`.
- **Target platforms**: Linux, macOS and Windows, on amd64 and arm64.
- **Dependencies**: Rust through `rustup`, and Git. Cargo fetches the rest.
- **Run everything**: `scripts/verify.sh`
- **Run tests**: `cargo test --locked`
- **Run benchmarks**, before a release: `cargo test --release --locked --test speed --test changed -- --ignored --nocapture --test-threads 1`, with nothing else running
- **Lint and format**: `cargo clippy --locked --all-targets -- -D warnings` and `cargo fmt --check`
- **Type check**: part of `cargo clippy`
- **Build or run**: `cargo run -- check`
- **Unusual**: cloud sessions reach GitHub through a proxy that may refuse tags, secrets and settings, so releases run entirely in Actions.

<!-- loadline start. `loadline init` writes this block and replaces it whole. Text outside it is safe. -->
## Loadline

The command `loadline` keeps the documents that agents rely on here small, linked and current. If it is missing, use `gh loadline` instead, or see https://github.com/LucasHolik/gh-loadline for how to install it.

- Before you change code, run `loadline context <path>` for each file or folder. It prints the decisions, bugs and edge cases that apply there.
- Before you commit, run `loadline check`, and correct what it reports.
- To record a decision, bug or edge case, run `loadline new decision "<title>" --path "<file>"`, or `bug` or `edge-case`. Then write the text in the file that it prints.
- If a file is too long, shorten it. Never raise a limit in loadline.toml or a number in loadline-baseline.toml unless a person agrees.
<!-- loadline end -->
