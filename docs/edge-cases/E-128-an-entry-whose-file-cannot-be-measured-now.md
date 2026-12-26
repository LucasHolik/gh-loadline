---
id: E-128
title: An entry whose file cannot be measured now
status: handled
paths:
  - src/baseline.rs
---

because it or an import cannot be read, is too large, is ignored and not here, or was left out by a sparse checkout. The entry stays, and `loadline baseline` says so. Handled: the tests in `unknown_sizes`.
