# Plan: phase 0, name claim

Phase 1 is planned here once 0.0.1 is published. Both parts are in one PR.

## Part 1: a small, useful `loadline check`

**Status**: in progress

**Goal**: `loadline check` reports the estimated tokens in the AGENTS.md and CLAUDE.md at the top of the repository, and fails if either is over 4,000.

**Changes**

- `src/main.rs`: the `check` subcommand, and exit codes 0, 1 and 2. Errors go to stderr as one message that names the problem and the next step.
- `src/repo.rs`: `Repo::discover()` finds the top of the current repository by running `git rev-parse`. `Repo::read(path) -> Result<Vec<u8>, ReadError>` reads a file by repository path and refuses anything that resolves outside the repository. `ReadError` tells apart a path that does not exist, one that leads outside the repository, one that is not a regular file, and other failures. Phase 1 builds on this module.
- `src/tokens.rs`: `estimate(&[u8]) -> usize`, following D-004.
- `src/check.rs`: runs the check and formats the report.
- `README.md`: early development notice, what works, how to install, that Loadline cannot tell whether a document is true, and that imports are not followed yet.

**Output**

- Within limits: one line, such as `ok: AGENTS.md 2,740 tokens, CLAUDE.md 3 tokens (limit 4,000, estimated)`.
- Over a limit: one line for each file over, giving its size, the limit and what to do, then a summary. Exit 1.
- No entry files: says so and exits 0.
- An entry file that cannot be measured is a problem, because its size cannot be enforced: a symlink that leads out of the repository, a broken symlink, or a file that cannot be read. One line names it and says why. Exit 1.
- A folder with the name of an entry file is not an entry file, and is ignored.
- The report goes to stdout. Only wrong usage and internal failures, such as no repository or no Git, go to stderr, with exit 2.

**Tests**: integration tests run the binary in temporary Git repositories. Cover E-001, E-002, E-004 to E-006, E-010 to E-013 and E-017, a file exactly at the limit, and one just over. Unit tests cover `estimate`. Creating symlinks on Windows needs a privilege, so those tests may be limited to Unix, with the reason.

**Acceptance criteria**: the tests pass on all three platforms, `cargo publish --dry-run` succeeds, and the package holds only source, README, licence and Cargo files.

**Existing tests affected**: none.

## Part 2: publish 0.0.1

**Status**: todo

**Goal**: merging a version change publishes the crate.

**Changes**: the version in `Cargo.toml` becomes 0.0.1 in the same PR that adds the workflow, so that 0.0.0 is never published, and the workflow refuses to publish 0.0.0. `.github/workflows/release.yml` runs on pushes to main. It asks crates.io whether the version in `Cargo.toml` is already published. If it is not, the workflow runs the tests on all three platforms and publishes. Safe to re-run. The token reaches only the publishing step. If the secret is missing, the run says so and tries trusted publishing (D-010). The first publish needs the token, because trusted publishing only works for a crate that already exists. Phase 1 extends this file with binaries, tags and GitHub releases.

**Tests**: `cargo publish --dry-run`, a review of the workflow, and the release itself.

**Acceptance criteria**: 0.0.1 is on crates.io, `cargo install loadline` works, and a push that does not change the version publishes nothing.

**Existing tests affected**: none.
