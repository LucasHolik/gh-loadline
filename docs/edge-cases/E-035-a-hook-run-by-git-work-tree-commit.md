---
id: E-035
title: A hook run by `git --work-tree=... commit`
status: handled
paths:
  - src/hook.rs
---

Git passes `GIT_WORK_TREE=.`, so a hook that changes folder checks only that folder. The hook of `init --hook` does not. Handled for that one: `a_working_tree_given_to_git_is_the_one_that_is_checked`.
