---
id: D-035
title: Edge cases can be `accepted`
status: accepted
date: 2026-12-25
paths:
  - docs/edge-cases/**
  - src/config.rs
---

- **Context**: this repository's own logs, converted into 142 records in a temporary copy. Of 108 edge cases, 38 were not handled, and 34 of those say "low priority" or "no plan to". As `open`, they would fill `status` for ever, and `context` would print them before the decisions that a file cites.
- **Choice**: a second active status, `accepted`, for one that is known and will stay as it is. With it, 4 were open. The order of `context` and its limit of 4,000 tokens stay: a source file of this repository had up to 36 records, all of which fitted in 4,500, and those cut were listed by title.
- **Also seen**: IDs that are only examples in this project's own unit tests count as citations (E-124).
- **Decided by**: overseer, 2026-12-25.
