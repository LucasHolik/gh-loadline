---
id: E-103
title: A `git loadline` alias run from a subfolder
status: handled
paths:
  - src/repo/asked.rs
---

Git runs it from the top, with the subfolder in `GIT_PREFIX`, which counts only where it can mean that (D-042). Handled: the tests in `tests/alias.rs`. Not handled, low priority: hooks such as `pre-push`, `bisect run` and `rebase -i -x` look the same, so a path that exists both in the subfolder and at the top means the one in the subfolder, and an alias that runs `git` again (`!git loadline`) loses the subfolder, as does one where the user has exported `GIT_SEQUENCE_EDITOR=:`.
