---
id: D-030
title: What `context` prints
status: accepted
date: 2026-12-24
paths:
  - src/context.rs
  - src/context/report.rs
---

- **The promise**: everything on stdout, in text and in JSON, is within `--limit`. The lowest is 500 tokens, because less has no room for a record and the notes. Records are printed whole or listed, never cut. Notes get at most half the room, and the list of records that did not fit keeps an eighth, but never at the cost of the best record. Each list that is cut says how much is missing.
- **Bodies are indented by two spaces**, and no other line is, so that the text of a record cannot pass for Loadline's own.
- **Records with mistakes**: used as usual if they can be. One that cannot be read, or has a pattern that is not valid, is named first with its problem, because without a `[records]` table `check` would not explain it. This replaces the advice to run `check`.
- **A pattern that names a folder** counts for everything in it, although `check` calls it an error, because leaving the record out would be worse.
- **Retired records** are only counted, unless `--all` is given. A cited one that was superseded leads to its replacement, or to a line that says it is not known and which files it may be.
- **No confident "none"**: when the repository has no records, the output says where it looked. It also counts files that may be records but were left out by a sparse checkout. A file whose name has an ID but that has no frontmatter is named if something cites the ID, and always if it starts with a merge conflict.
- **The advised limit** is one at which every record is printed whole, by laying the output out again. Lists of notes may still be cut there.
- **`status` is `passed`** in JSON whenever the command could run, so that `error` means the same for every command.
- **Decided by**: overseer, 2026-12-24.
