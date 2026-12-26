---
id: E-124
title: IDs in code that are only examples, as in this project's own tests
status: open
paths:
  - src/citations.rs
---

They count as citations, so `context` prints records that have nothing to do with the file, `check` warns about those that no record has, and `new` passes over them. Not handled, phase 4.
