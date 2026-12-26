---
id: E-178
title: Two runs of `new --supersedes` for one record at the same moment
status: handled
paths:
  - src/new.rs
  - src/writing.rs
---

One succeeds, and the other undoes its work and says so. Of 150 pairs that were started together, 6 left two records with one ID, which `check` finds and `renumber` settles. Not handled further, low priority.
