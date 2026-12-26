---
id: E-124
title: IDs in code that are only examples, as in this project's own tests
status: handled
paths:
  - src/citations.rs
---

They count as citations, so `context` prints records that have nothing to do with the file, `check` warns about those that no record has, and `new` passes over them. Handled by `ignore_ids_in` (D-048): `check_finds_nothing_about_an_id_there`, `new_gives_an_id_that_only_examples_have`.
