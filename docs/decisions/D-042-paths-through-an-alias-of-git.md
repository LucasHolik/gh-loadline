---
id: D-042
title: Paths through an alias of Git
status: accepted
date: 2026-12-25
paths:
  - src/repo/asked.rs
---

- **Context**: Git runs an alias such as `!gh loadline` from the top, and puts the folder where the person was in `GIT_PREFIX` (E-103). Hooks, `rebase -x`, `bisect run` and editors get the variable too, where paths lead from the top.
- **Choice**: it counts only if the current folder is the top, it is the plain path of a folder in the repository, and no variable shows that a hook of a commit or merge, or a rebase that is not interactive, is running. The others cannot be told from an alias: hooks such as `pre-push`, `post-checkout` and `pre-rebase`, `bisect run`, and `rebase -i -x`. So if nothing is at the path in that folder, but something is there from the top, the top counts, and `context` says so. An error about a missing file says from which folder the path was looked up.
- **Price**: in those, started from a subfolder, a path that exists in both places means the one in the subfolder.
- **Decided by**: overseer, 2026-12-25.
