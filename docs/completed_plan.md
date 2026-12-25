# Completed phases

Each finished phase is summarised here. Earlier entries are never rewritten.

## Phase 0: name claim (0.0.1, 2026-12-24)

- **Built**: the repository, CI on three platforms, `loadline check` for the AGENTS.md and CLAUDE.md at the top of a repository, and a release workflow that publishes to crates.io.
- **Key decisions**: a binary with no public library (D-002), token estimates that are the same on every platform (D-004), Intel runners for macOS tests while arm64 ones are scarce (D-009), and a publishing workflow that moves to trusted publishing when the token is deleted (D-010).
- **Deferred to phase 1**: nested entry files, imports, configurable limits, binaries, tags and GitHub releases.

## Phase 1: check (0.1.0, 2026-12-24)

- **Built**: `loadline check` finds every agent entry file, follows imports, reads limits from `loadline.toml`, and reports errors, warnings and notes as text or JSON, with `--strict` for CI. One workflow tests, builds for six platforms, publishes and releases, and another installs the result on each of them.
- **Key decisions**: only `*` and `**` in limits, with the most specific key winning (D-017). A warning is a probable mistake, and a note is only information (D-019). A stable JSON format with a writer of our own (D-020). A version belongs to the commit it was published from (D-021). One text gets one error (D-025).
- **Evidence**: run on 248 public repositories. The default limit of 4,000 held up, and the reports changed because of what was seen (D-024, D-025). It takes about 50 ms on 5,000 files, against a goal of one second.
- **Learnt**: the first review of every part found something real, more often in messages, tests and documents than in the program. Real repositories showed what those reviews did not.
- **Deferred**: checks of skills and other agent files (E-064), and the edge cases marked as low priority.

## Phase 2: records (0.2.0, 2026-12-25)

- **Built**: decisions, bugs and edge cases as one file each. `check` validates them, their links and what cites them, if `loadline.toml` has a `[records]` table. `context` finds every record that applies to a path, within a fixed size. `show`, `status`, `new` and `renumber` arrived with it. Releases have notes written for users.
- **Key decisions**: `saphyr-parser` alone for frontmatter (D-026), checks only where somebody asked for them (D-027), output that is never over its limit and never leaves anything out in silence (D-030), one module that writes, all changes or none (D-033), IDs above those of every branch and log (D-034), and edge cases that are `accepted` (D-035).
- **Evidence**: this repository's own logs as 142 records. A reviewer compared `check` with 0.1.0 on 2,800 random repositories without a `[records]` table: only the promised note was new. On 5,000 files with 500 records, reading commands take up to 0.2 s and writing ones up to 0.7 s.
- **Learnt**: every first review found real problems again. The worst were in how parts work together: superseding a decision hid it from `context`, and a list kept for each record took 1 GB for a repository of 2 MB. Tests with a time bound fail when several agents test at once, so runs should wait for each other.
- **Deferred**: IDs in code that are only examples (E-124) and fields that Loadline does not know (E-112), both to phase 4.
