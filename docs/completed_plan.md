# Completed phases

Each finished phase is summarised here. Earlier entries are never rewritten.

## Phase 0: name claim (0.0.1, 2026-12-24)

- **Built**: the repository, CI on three platforms, `loadline check` for the AGENTS.md and CLAUDE.md at the top of a repository, and a release workflow that publishes to crates.io.
- **Key decisions**: a binary with no public library (D-002), token estimates that are the same on every platform (D-004), Intel runners for macOS tests while arm64 ones are scarce (D-009), and a publishing workflow that moves to trusted publishing when the token is deleted (D-010).
- **Deferred to phase 1**: nested entry files, imports, configurable limits, binaries, tags and GitHub releases.
