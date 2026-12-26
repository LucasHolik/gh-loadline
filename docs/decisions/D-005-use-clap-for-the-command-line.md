---
id: D-005
title: Use clap for the command line
status: accepted
date: 2026-12-24
paths:
  - Cargo.toml
  - src/main.rs
---

- **Options**: `clap`, a smaller parser such as `lexopt`, or the standard library.
- **Choice**: `clap` 4 with derive. It is widely used and actively maintained. Its generated help and suggestions for mistyped commands matter, because agents learn the tool from `--help` and from errors. It also exits with 2 on wrong usage, as the specification asks. The cost is about ten small dependencies.
- **Decided by**: overseer, 2026-12-24.
