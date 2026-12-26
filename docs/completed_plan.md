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

## Phase 3: adoption (0.3.0, 2026-12-26)

- **Built**: `loadline init` goes from nothing to a passing `check`: a config, a short block in AGENTS.md, a CLAUDE.md that imports it, and a baseline with every file that is too long already. `init --hook` makes `git commit` run the check. `import` splits a long log into records, and shows them first. `baseline` lowers recorded sizes, and never raises one.
- **Key decisions**: a baseline whose entries only fall, except for text that Loadline itself adds (D-038, D-043), logs that are read by few and strict forms, so that a status is never guessed (D-039, D-045), all records or none, with links that lead where they led (D-040), a hook that is only ever created in the repository's own folder, and lines to add for whoever has a hook or a manager already (D-044).
- **Evidence**: `init` and `import` were tried on 61 public repositories, 32 of them with logs. `check` passed after `init` in all of them, 23 of which failed it before. The texts of 555 imported entries were compared, and all were right. From download to first useful output takes under a second.
- **Learnt**: the trial on real repositories found more that mattered than the reviews of single parts. Most real logs have other prefixes than ours, and a wrong status in silence was the worst fault. Following every printed step to the letter, by a program and by hand, finds what reading does not. A test that fails once in a thousand runs was a real race (B-007). Most parts needed three attempts, so parts should be smaller, and what a part promises has to be a finite list.
- **Deferred to phase 4**: the edge cases marked as low priority, and what E-112 and E-124 describe.
