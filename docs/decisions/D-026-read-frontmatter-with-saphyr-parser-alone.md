---
id: D-026
title: Read frontmatter with saphyr-parser alone
status: accepted
date: 2026-12-24
supersedes:
  - D-003
paths:
  - Cargo.toml
  - src/frontmatter.rs
---

- **Context**: closes D-003. Loadline needs a flat list of fields, the line of each mistake, and the place of a value so that it can change one without touching the rest.
- **Options**: `saphyr` 0.4.1, `yaml-rust2` 0.13.2, or `saphyr-parser` 0.4.1, the part of `saphyr` that only reports what it reads.
- **Choice**: `saphyr-parser`. Tried on 2026-12-24: it gives the line and the exact place of every value. It leaves values as text, so a title of `2024` or `true` stays as written, while the others turn them into a number and a boolean. Aliases are not expanded, so they cannot fill the memory. 200,000 open brackets were refused in under a millisecond, and 200,000 nested lists took 44. It brings `arraydeque` and `thiserror`, and `saphyr` itself would add several more. It works with Rust 1.85.
- **Take care**: positions count characters, not bytes, even where its own errors say "byte", and a byte order mark is one character. The place of a value includes its tag, and the last new line of a block.
- **Decided by**: overseer, 2026-12-24.
