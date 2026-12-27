---
id: B-015
title: Prettier changes the block in AGENTS.md, and init changes it back
status: open
date: 2026-12-27
paths:
  - src/block.rs
---

- **Steps**: with 0.4.0, run `loadline init` in a repository that has an AGENTS.md, then `prettier --write AGENTS.md` (Prettier 3.10.3, default settings). It adds a blank line after the start mark and one before the end mark. The next `loadline init` says that the block "had other text, from somebody who edited it or from another version of Loadline", and takes both out again. Neither should change what the other wrote.
- **Severity**: medium. `check` passes either way, but a repository that checks formatting with Prettier cannot satisfy both tools, and the message blames somebody who did nothing.
- **Location**: `TEXT` and `explain_lost` in `src/block.rs`.
