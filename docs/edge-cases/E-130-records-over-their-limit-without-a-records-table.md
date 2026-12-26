---
id: E-130
title: Records over their limit without a `[records]` table
status: handled
paths:
  - src/baseline.rs
---

`check` says nothing about their entries, and `loadline baseline` keeps them. Handled: `without_a_table_they_keep_the_entries_that_they_will_need`.
