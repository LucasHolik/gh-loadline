---
id: E-158
title: A hook, a hook manager or `core.hooksPath` that is there already
status: handled
paths:
  - src/hook.rs
  - src/hook/managers.rs
  - src/repo/hook.rs
---

Nothing is written, and the lines to add are printed. After they are added to a file that serves more than this hook, each run still names the file, because only the manager knows what runs before a commit. Handled: `a_hook_manager_gets_lines_to_add_and_no_hook`, `a_manager_without_lines_is_named_with_its_file`, `every_version_of_husky_gets_what_it_needs`, `a_mention_of_the_check_that_no_commit_runs_does_not_count`, `the_hook_of_loadline_in_a_shared_folder_runs_the_check`, `a_hook_of_somebody_else_stays_and_can_run_the_check_too`, `nothing_is_written_where_the_folder_of_hooks_was_chosen`.
