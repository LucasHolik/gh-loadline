---
id: E-187
title: Example IDs in generated Markdown before there is a records table
status: accepted
date: 2026-12-26
paths:
  - src/init/table.rs
---

`init` then says to put backticks around them, which is no use in a generated file. Adding the table by hand with `ignore_ids_in` is the way out, but `init` does not say so. With the table, `check` too names only backticks for a missing record in Markdown. Not handled, low priority.
