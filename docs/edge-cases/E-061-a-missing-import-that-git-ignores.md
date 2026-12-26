---
id: E-061
title: A missing import that Git ignores
status: handled
paths:
  - src/check.rs
  - src/imports.rs
---

A note, because it may exist on other machines (D-025). A person's own ignore file counts, so it can be a note for them and a warning in CI. Handled: the tests about ignored files in `tests/check.rs`, such as `a_missing_file_beyond_a_link_may_be_ignored`.
