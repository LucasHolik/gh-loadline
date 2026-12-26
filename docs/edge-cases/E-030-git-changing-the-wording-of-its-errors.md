---
id: E-030
title: Git changing the wording of its errors
status: handled
paths:
  - src/repo.rs
---

Only `not a git repository (or any` is relied on, checked with Git 2.43, 2.55 and 2.56. If it changes, users still see Git's own message and exit code 2. Handled: `outside_a_repository_is_an_error`.
