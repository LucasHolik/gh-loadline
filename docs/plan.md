# Plan: phase 0, name claim

Phase 1 is planned here once 0.0.1 is published.

## Part 1: a small, useful `loadline check`

**Status**: todo

**Goal**: `loadline check` reports the estimated tokens in the AGENTS.md and CLAUDE.md at the top of the repository, and fails if either is over 4,000.

**Changes**

- `src/main.rs`: the `check` subcommand, and exit codes 0, 1 and 2. Errors go to stderr as one message that names the problem and the next step.
- `src/repo.rs`: `Repo::discover()` finds the top of the current repository by running `git rev-parse`. `Repo::read(path)` reads a file by repository path and refuses anything that resolves outside the repository. Phase 1 builds on this module.
- `src/tokens.rs`: `estimate(&[u8]) -> usize`, following D-004.
- `src/check.rs`: runs the check and formats the report.
- `README.md`: early development notice, what works, how to install, and that imports are not followed yet.

**Output**

- Within limits: one line, such as `ok: AGENTS.md 2,740 tokens, CLAUDE.md 3 tokens (limit 4,000, estimated)`.
- Over a limit: one line for each file over, giving its size, the limit and what to do, then a summary. Exit 1.
- No entry files: says so and exits 0.

**Tests**: integration tests run the binary in temporary Git repositories. Cover E-001, E-002, E-004 to E-006, E-010 to E-013 and E-017, a file exactly at the limit, and one just over. Unit tests cover `estimate`.

**Acceptance criteria**: the tests pass on all three platforms, `cargo publish --dry-run` succeeds, and the package holds only source, README, licence and Cargo files.

**Existing tests affected**: none.

## Part 2: publish 0.0.1

**Status**: todo

**Goal**: merging a version change publishes the crate.

**Changes**: `.github/workflows/release.yml` runs on pushes to main. It asks crates.io whether the version in `Cargo.toml` is already published. If it is not, the workflow runs the tests on all three platforms and publishes. Safe to re-run. The token reaches only the publishing step. Phase 1 extends this file with binaries, tags and GitHub releases.

**Tests**: `cargo publish --dry-run`, a review of the workflow, and the release itself.

**Acceptance criteria**: 0.0.1 is on crates.io, `cargo install loadline` works, and a push that does not change the version publishes nothing.

**Existing tests affected**: none.
