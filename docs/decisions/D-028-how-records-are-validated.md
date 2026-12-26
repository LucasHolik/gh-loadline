---
id: D-028
title: How records are validated
status: accepted
date: 2026-12-24
paths:
  - src/records.rs
---

- **Unreadable or merely wrong**: a record whose ID, title, status or paths cannot be told is unreadable, and later commands name it instead of using it. One with any other mistake, such as a wrong name or a repeated ID, is an error for `check` but still usable, because leaving it out would hide what it says.
- **One mistake, one finding**: a file copied without a new `id` is reported for its name and not as a duplicate too, and records that an unreadable one may supersede are not reported. While a file has two IDs, or two files share one, loops and statuses that depend on it are not reported either. They appear once that is corrected.
- **Limits on reading**: frontmatter over 64 KiB is an error, which bounds time and memory. No more is searched for an ID. The text of a record is not kept, but read again when a command prints it. Bytes that are not UTF-8 are an error only there. In the body they are replaced, as in other documents.
- **Shapes**: `paths` and `supersedes` may be one text instead of a list, because that cannot mean anything else.
- **Binary records**: skipped if only a glob in `[limits]` matches them, like other files. Without a matching key, the limit for records applies, so that none is passed over in silence.
- **Correction to D-026**: the place that `saphyr-parser` gives for quoted text includes a comment after it. `frontmatter.rs` corrects this.
- **Tests changed**: two in `tests/config.rs` used `records` as an unknown key. One now uses `rules`, and the other expects `[RECORDS]` to suggest `records`.
- **Decided by**: overseer, 2026-12-24.
