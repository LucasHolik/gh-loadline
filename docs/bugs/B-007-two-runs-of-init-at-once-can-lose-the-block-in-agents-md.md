---
id: B-007
title: Two runs of `init` at once can lose the block in AGENTS.md
status: fixed
---

- **Steps**: start `loadline init` four times at the same moment in a repository with an AGENTS.md. Now and then one exits with 0, but AGENTS.md has no block. Two runs replaced it with the same text, then the slower one could not create a file that the other had created, and undid its own changes, and with them those of the other. The next run repairs it. CI on Linux found it.
- **Severity**: medium. No text of a person is lost, but the output is false.
- **Location**: `src/init.rs`, which changed AGENTS.md before it created files, and `Repo::write`.
- **Status**: fixed in phase 3, part 6a. New files come first, so that a run that is too late stops before it changes one. If only replacements are left, one that another run of `init` has made already is not undone (`Change::Ensure`). Other commands undo their own work, because two runs of `new` do not do the same. Regression tests: `new_files_come_before_one_that_is_changed`, `a_change_that_another_run_has_made_is_no_failure`, and `runs_at_the_same_moment_do_no_harm`.
