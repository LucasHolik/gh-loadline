---
id: E-014
title: Worktrees, submodules and shallow clones
status: handled
paths:
  - src/repo.rs
---

`check` covers the worktree it runs in, and does not descend into submodules, which are separate repositories. Handled: `a_linked_worktree_is_checked_instead_of_the_main_one`, `a_submodule_is_checked_separately_from_its_parent`, `an_untracked_nested_repository_is_left_out`, `a_shallow_clone_is_checked`.
