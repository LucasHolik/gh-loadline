---
id: D-050
title: Conflict markers are an error
status: accepted
date: 2026-12-26
paths:
  - src/conflicts.rs
  - src/logs/moved.rs
  - src/markdown/anchors.rs
---

- **Context**: `git commit -a` after a merge with conflicts commits the markers without a word. It happened here in `docs/plan.md`, and an agent then reads both versions as true.
- **Choice**: an error in every document that agents rely on: entry files with what they import, records and files with a limit. It needs no config, because nobody wants them. Other files are left to compilers and to `git diff --check`.
- **What counts**: a line that begins with exactly seven `<` and then ends or goes on with a space. `=======` alone underlines a heading in Markdown, and `>>>>>>>` alone is a quote in a quote, so the latter counts only after a line of `=======`. Code between fences in Markdown does not count, so that a document can explain a conflict.
- **Frontmatter**: with a `[records]` table it keeps the kind `record-invalid-frontmatter`, because the JSON is public, and there is no second error. Without the table it is `merge-conflict`, like all others.
- **Not reported**: a file whose first line is the mark, if there is no `[records]` table and no limit for it. It has no frontmatter, so nobody knows that it is a record (D-027).
- **Links to headings in `import`** (changes D-040, B-011): one that leads to a heading in the same entry stays in the record, by the names that GitHub gives to headings, numbers such as `context-1` included. If that cannot be told, the link leads to the log and is listed, as before. It cannot if the log has a heading in HTML, or an `id` or `name` in HTML with that name, or if two headings differ only by characters that the standard library cannot class as letters or punctuation. The rule is still that a link leads where it led before.
- **Test changed**: `a_file_with_a_merge_conflict_is_listed_once` expected `check` to pass on a file with markers. It still tests that the file is listed once, and now that it has one error.
- **Decided by**: overseer, 2026-12-26.
