---
id: E-199
title: Prettier adds lines to a block in a file at its number in the baseline
status: accepted
date: 2026-12-27
paths:
  - src/block.rs
  - src/config/baseline.rs
---

An AGENTS.md is exactly at its number in `loadline-baseline.toml`, with the block of 0.4.0, and Prettier adds the two blank lines before `init` does. `check` fails, because the file is a token longer, and `init` has nothing to write and gives no room. Accepted, because `init` raises a number only for what it wrote itself (D-043). The release notes of 0.4.1 say to run `init` first, and what to do if Prettier was. A repository that is set up with 0.4.1 cannot get there.
