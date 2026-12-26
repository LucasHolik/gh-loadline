---
id: E-181
title: A clone of a local checkout and `context --changed`
status: accepted
date: 2026-12-26
paths:
  - src/repo/changed.rs
---

It compares with the branch that `origin/HEAD` names, which in such a clone is whatever the other checkout had checked out. So it can say that nothing has changed. The first line names what it compared with, and there is no option to choose another. Not handled, low priority: ask in the original checkout.
