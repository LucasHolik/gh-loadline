---
id: E-185
title: Files with ignored IDs that a sparse checkout left out
status: accepted
date: 2026-12-26
paths:
  - src/context.rs
  - src/next_id.rs
---

With `ignore_ids_in`, `context` and `new` still say that such a file could not be searched, although its IDs would not count. True, but of no use. Not handled, low priority.
