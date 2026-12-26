---
id: E-019
title: Running inside a Git hook, where GIT_DIR is set
status: handled
paths:
  - src/hook.rs
  - src/repo.rs
---

The same result as outside one (D-012). Handled: `git_dir_from_a_hook_does_not_change_the_result`. The files on disk are measured, not the staged content. The hook keeps it so (D-044), and CI checks what was committed: `the_files_on_disk_count_and_not_what_is_staged`.
