---
id: B-011
title: "`import` breaks a link to a heading in the same entry"
status: fixed
date: 2026-12-26
paths:
  - src/logs/moved.rs
---

- **Steps**: an entry in a log with a heading of its own, such as `#### Context`, and a link `[own](#context)` to it. `loadline import --write` moves both into the record, and changes the link to one that leads to the log, such as `../log.md#context`. It should stay as it is, because the heading is in the same file as before.
- **Severity**: low. The link is listed under those that lead to the log itself, so it is not silent.
- **Location**: `src/logs/moved.rs`.
- **Fix**: headings get the names that GitHub gives them, in the log and in the record (D-050). Test: `tests/import_headings.rs`.
