---
id: D-018
title: Use toml and globset for the config
status: accepted
date: 2026-12-24
paths:
  - Cargo.toml
  - src/config/source.rs
  - src/patterns.rs
---

- **Choice**: `toml` with only its parser, which gives the line of each mistake without `serde`, and `globset` without default features. Both are widely used and actively maintained. Together they add ten crates to the build.
- **Alternatives**: `toml_edit`, which is larger and only needed to write files, and a glob matcher of our own, which would be small now that there are two wildcards but slower to get right for thousands of files.
- **Decided by**: overseer, 2026-12-24.
