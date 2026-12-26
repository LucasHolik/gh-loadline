---
id: E-060
title: Files that share one text
status: handled
paths:
  - src/repeats.rs
---

Reported once (D-025). Handled: the tests in `tests/repeats.rs`. Files that import one long file with no limit of its own still get an error each, until that file is given a limit.
