---
id: B-014
title: The advice for a record that is too long is meant for entry files
status: open
date: 2026-12-27
paths:
  - src/check.rs
---

- **Steps**: make a record longer than 1,500 tokens, and run `loadline check`. The error says "Shorten it, or move detail that is not needed for every task into other files and mention them by path." That is right for a file that agents load in every session. A record is read only for its paths, so it should say to shorten it, or to split it into two records.
- **Severity**: low. The check itself is right, and "Shorten it" is good advice.
- **Location**: the next step that `src/check.rs` gives for every file over its limit. Tests in `tests/` have the text for entry files, which stays.
