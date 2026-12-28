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

## Phase 4: use it on itself (0.4.0, 2026-12-26)

- **Built**: this repository's logs are 230 records, and more since. IDs that are only examples can be ignored with `ignore_ids_in` (D-048). `import` names every entry with a sentence that begins with a denial, such as "Not handled" (D-049). Conflict markers are an error (D-050). The README is for strangers, and the rules are in `docs/reference.md` (D-051). `scripts/verify.sh` tests permissions as root too.
- **Key decisions**: files whose IDs count nowhere are named in `loadline.toml` (D-048), a denial is quoted and never read as a status (D-049), a conflict is an error without any config (D-050), and the block asks agents to read before they write (D-052).
- **Evidence**: the trial in D-052, and agents that had only the README. A check of 5,000 files takes 47 ms, and with 500 records 0.11 s. Reading commands take up to 0.14 s and writing ones up to 0.5 s, as before.
- **Learnt**: following our own steps showed what no review had: 74 wrong statuses, 135 warnings about example IDs, a merge conflict that was committed, and a README that nobody new could have read. A trial with a control says more than one without. The first trial of the block looked like a success, and the control showed that agents without it do as well.
- **Deferred**: nothing. No record is open.

### The success criteria of the specification, assessed

1. **"Install to first useful output takes under a minute": true.** On a fresh GitHub runner, `gh extension install` and `gh loadline check` took under a second each, with 0.3.0. `cargo install` built it in 41 seconds on 4 busy cores, and may take longer than a minute on a slow computer. Two agents with only the README also set up a repository to a passing `check`.
2. **"Agents run `context` without being reminded": true for the one agent that we tried. "And it finds records they would have missed": not shown.** In 63 runs in small repositories (D-052), all 36 agents with the block tried to run `context`, and 35 got its output. All 63 did what the record said, with Loadline or without, because each had found it in a search of its own first. Most ran `context` only with their first attempt to edit or after it. All had the same records in some form, so this does not show what records themselves are worth. The agent in part 4a did meet three decisions that nobody had named to it. But most of what it got, 35 records, was noise from example IDs, it ran `context` for four files and not for small edits in eight others or before it moved tests, and that trial had no control and was not clean. Whether `context` helps in a large repository, with other agents, or with records that a search does not find, is not known. On a broad change it is too long to be of use: `--changed` gave 148 records for 35 files.
3. **"Entry files stop growing": not shown.** AGENTS.md went from 2,740 tokens to 3,163 in the two days before phase 4, although `check` ran in CI, because its limit is 4,000. What then kept it from growing was a number in the plan. So Loadline stops a file at its limit, not before, and somebody has to choose a limit that is close. Growth over months has not been seen, because the repository is three days old.
4. **"AGENTS.md gets shorter": barely.** It had 3,163 tokens before the block and has 3,160 with it. Our own rules in it went from 3,163 to 2,926, and Loadline's block takes the rest. The rules that the block covers shrank by about 120 tokens, half of what it costs. The rest came from shortening other sentences, and what a record should say moved to templates.

What is well supported is the part that needs no goodwill: sizes, records, links and citations that a check holds to rules. What `context` adds for agents that search well is open, and the next evidence has to come from another repository. That is why v1.0.0 waits.

## Patch 0.4.1, 2026-12-27: a block that Prettier leaves alone

- **Built**: the block in AGENTS.md has a blank line inside each mark, so that Prettier and `init` no longer undo each other (B-015), and `init` says when only blank lines were changed (D-054). The user asked for it.
- **Evidence**: Prettier 3.10.3 passes on the block, on new records and on the CLAUDE.md that `init` creates, but not on every imported record (E-197). The existing test `a_block_without_both_marks_stops_everything` changed, only in its line numbers.
- **Learnt**: the review found that the first release notes promised too much to whoever ran Prettier first (E-199).

## Patch 0.4.2, 2026-12-28: imported records that pass Prettier

- **Built**: if a log passes Prettier, so do the records that `import` makes from it, apart from the rare cases in E-200. Only blank lines and the alignment of tables differ from the log (D-055). The user asked for it, and agreed to change D-040.
- **Evidence**: random logs, formatted with Prettier 3.10.3 and imported. Of 10,601 records without the known exceptions, 10 differed. `import` is as quick as before.
- **Learnt**: reading the rules in Prettier's source, and then comparing thousands of random texts with it, found cases that no list of examples had. The Release run of 0.4.1 failed at first, because of a test with too tight a bound (B-016).
