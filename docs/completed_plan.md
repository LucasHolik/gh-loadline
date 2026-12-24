# Completed phases

Each finished phase is summarised here. Earlier entries are never rewritten.

## Phase 0: name claim (0.0.1, 2026-12-24)

- **Built**: the repository, CI on three platforms, `loadline check` for the AGENTS.md and CLAUDE.md at the top of a repository, and a release workflow that publishes to crates.io.
- **Key decisions**: a binary with no public library (D-002), token estimates that are the same on every platform (D-004), Intel runners for macOS tests while arm64 ones are scarce (D-009), and a publishing workflow that moves to trusted publishing when the token is deleted (D-010).
- **Deferred to phase 1**: nested entry files, imports, configurable limits, binaries, tags and GitHub releases.

## Phase 1: check (0.1.0, 2026-12-24)

- **Built**: `loadline check` finds every agent entry file, follows imports, reads limits from `loadline.toml`, and reports errors, warnings and notes as text or JSON, with `--strict` for CI. One workflow tests, builds for six platforms, publishes and releases, and another installs the result on each of them.
- **Key decisions**: only `*` and `**` in limits, with the most specific key winning (D-017). A warning is a probable mistake, and a note is only information (D-019). A stable JSON format with a writer of our own (D-020). A version belongs to the commit it was published from (D-021). One text gets one error (D-025).
- **Evidence**: run on 248 public repositories. The default limit of 4,000 held up, and the reports changed because of what was seen (D-024, D-025). It takes about 35 ms on 5,000 files, against a goal of one second.
- **Learnt**: the first review of every part found something real, more often in messages, tests and documents than in the program. Real repositories showed what those reviews did not.
- **Deferred**: checks of skills and other agent files (E-064), and the edge cases marked as low priority.
