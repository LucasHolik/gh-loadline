---
id: B-015
title: Prettier changes the block in AGENTS.md, and init changes it back
status: fixed
date: 2026-12-27
paths:
  - src/block.rs
---

- **Steps**: with 0.4.0, run `loadline init` in a repository that has an AGENTS.md, then `prettier --write AGENTS.md` (Prettier 3.10.3, default settings). It adds a blank line after the start mark and one before the end mark. The next `loadline init` says that the block "had other text, from somebody who edited it or from another version of Loadline", and takes both out again. Neither should change what the other wrote.
- **Severity**: medium. `check` passes either way, unless the file is at its number in the baseline (E-199), but a repository that checks formatting with Prettier cannot satisfy both tools, and the message blames somebody who did nothing.
- **Location**: `TEXT` and `explain_lost` in `src/block.rs`.
- **Fixed**: the block has a blank line inside each mark, and `init` says so when only blank lines differ (D-054). `the_block_has_one_blank_line_inside_each_mark`, `the_block_as_prettier_writes_it_is_left_alone` and `the_block_of_0_4_0_only_gets_its_blank_lines` in `tests/init.rs` fail without it.
