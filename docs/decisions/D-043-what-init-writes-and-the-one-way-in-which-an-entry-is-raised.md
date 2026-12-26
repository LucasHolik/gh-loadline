---
id: D-043
title: What `init` writes, and the one way in which an entry is raised
status: accepted
date: 2026-12-25
paths:
  - src/block.rs
  - src/config/baseline.rs
  - src/init.rs
  - src/init/**
  - src/repo/planned.rs
---

- **One view**: `Repo::with` gives the repository as it will be, with files that are not written yet. `check`, the baseline, the choice about `[records]` and `--dry-run` all work on it unchanged, so the report cannot differ from what is done. Then everything is written, or nothing. The baseline comes first, so that the next run can complete one that was killed.
- **Exception to D-038**: once there is a baseline, `init` adds or raises an entry only for what it wrote itself, which is the block in AGENTS.md, and an AGENTS.md or CLAUDE.md that it created. A file gets room only if it was allowed its size before this run and is not after it, and then exactly its new size. A new CLAUDE.md gets what AGENTS.md may have plus its own line, and not what AGENTS.md is over that. So one that had an error keeps it, and the output says so. Without this, a new version of the block would break the check of everybody whose AGENTS.md is in the baseline. There are two prices, and the change to the baseline shows both in review. Somebody who deletes the block, fills its place and runs `init` again gains its size, about 220 tokens, each time. And if AGENTS.md has an entry, somebody who removes CLAUDE.md from Git and runs `init` gets a CLAUDE.md with as much room as AGENTS.md, whatever is then written in it.
- **The `[records]` table** is written only in a new `loadline.toml`, and only if `check` would then find no error apart from length, and no document cites an ID that no record has. Otherwise the output has the reason, what to do first and the table to add.
- **No CLAUDE.md if another AGENTS.md has none beside it**: Claude Code reads AGENTS.md itself from version 2.1.277, but only where no CLAUDE.md, `.claude/CLAUDE.md` or CLAUDE.local.md is in the folder or above it (its documentation, 2026-12-25). A new one at the top would stop it reading the others. In a repository with only one AGENTS.md, CLAUDE.md is created, because it works in every version. If somebody's CLAUDE.local.md is all that is in the way, the output says so, because it affects only them. A file that Git does not track never decides what is written for everybody.
- **Refused, with nothing changed**: a mark of the block that is missing, doubled or in code, a file that ends in open code or an open comment, and one of the four files that was deleted but is still tracked, was left out by a sparse checkout, or has other upper and lower case letters.
- **`import` leads to `init`** (changes D-040): without a `[records]` table, its steps end with "Run `loadline init`", and of the two only `init` names the table, the errors that come before it, and a baseline. Before, `import` ran a third `check` and printed the table and the lines for a baseline by hand. Then the two commands contradicted each other: both had people add the table, one said to shorten a file that the other accepted, and a baseline written by hand kept `init` from accepting the files that are too long already. If there are logs, the steps of `init` stop at importing them, which leads back to `init`, because more can only be said truly after that.
- **Logs are found by their entries**: every document with an ID that no record has is tried as a log, so one is named even if its IDs are cited elsewhere first.
- **Tests changed**: in `tests/import_write.rs`, those that expected lines for a baseline, a new `loadline.toml` or the table from `import`: `a_file_with_only_a_version_is_enough`, `without_a_file_init_is_named` (renamed), `import_and_init_can_be_run_in_either_order`, `following_every_step_makes_check_pass`, `a_config_without_the_table_gets_only_a_line`, and `the_logs_of_this_repository_become_records`, which would have checked nothing. All still follow the printed steps to a passing `check`.
- **Decided by**: overseer, 2026-12-25.
