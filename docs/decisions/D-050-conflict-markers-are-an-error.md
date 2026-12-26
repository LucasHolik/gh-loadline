---
id: D-050
title: Conflict markers are an error
status: accepted
date: 2026-12-26
paths:
  - src/check.rs
  - src/logs/moved.rs
---

- **Context**: `git commit -a` after a merge with conflicts commits the markers without a word. It happened here in `docs/plan.md`, and an agent then reads both versions as true.
- **Choice**: an error in every document that agents rely on: entry files, records and files with a limit. It needs no config, because nobody wants them. Other files are left to compilers and to `git diff --check`.
- **What counts**: a line that begins with exactly seven `<` and then ends or goes on with a space. `=======` alone underlines a heading in Markdown, and `>>>>>>>` alone is a quote in a quote, so the latter counts only after a line of `=======`. Code in Markdown does not count, so that a document can explain a conflict.
- **Links to headings in `import`** (changes D-040, B-011): one that leads to a heading in the same entry stays in the record, by the names that GitHub gives to headings. The rule is still that a link leads where it led before.
- **Decided by**: overseer, 2026-12-26.
