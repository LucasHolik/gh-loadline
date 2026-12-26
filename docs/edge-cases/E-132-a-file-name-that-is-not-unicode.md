---
id: E-132
title: A file name that is not Unicode
status: accepted
paths:
  - src/config/baseline.rs
---

It cannot have an entry, because TOML cannot hold it, so such a file over its limit always fails. Not handled, low priority.
