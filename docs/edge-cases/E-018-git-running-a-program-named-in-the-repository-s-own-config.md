---
id: E-018
title: Git running a program named in the repository's own config
status: handled
paths:
  - src/repo.rs
  - src/repo/changed.rs
---

`core.fsmonitor` can name one, and in a partial clone, fetching a missing object can run one, or a hook. All of this is switched off for every Git command. Handled: the tests in `programs_named_in_the_config`.
