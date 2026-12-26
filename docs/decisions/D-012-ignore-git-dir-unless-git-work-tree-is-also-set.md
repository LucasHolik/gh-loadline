---
id: D-012
title: Ignore GIT_DIR unless GIT_WORK_TREE is also set
status: accepted
date: 2026-12-24
paths:
  - src/repo.rs
---

- **Context**: Git sets `GIT_DIR` when it runs hooks. On its own it makes Git treat the current folder as the top of the working tree, which is wrong in a subfolder.
- **Choice**: remove `GIT_DIR` and `GIT_COMMON_DIR` when `GIT_WORK_TREE` is not set, and let Git find the repository from the current folder. When both are set, someone chose them, so respect them.
- **Decided by**: overseer, 2026-12-24.
