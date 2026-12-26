---
id: D-015
title: How imports are found and counted
status: accepted
date: 2026-12-24
paths:
  - src/entry.rs
  - src/imports.rs
---

- **Choice**: follow the rules Claude Code documents for `@path` imports. Where its documentation is silent, the paths in a symlinked file are relative to the file it leads to, and `@a.md#heading` means `a.md`. Any imported text file is searched for further imports.
- **Copilot**: `.github/copilot-instructions.md` follows no imports, because Copilot does not document any.
- **Counting**: the total is the sum of the estimates for each file, so it always matches the sizes printed. Each file counts once for each entry file.
- **Notes**: an import that is not counted is named once in the report, under the first entry file that reaches it. A word after `@` that matches no file is a mention unless it ends in `.md`.
- **Tests changed**: `reports_both_entry_files_on_one_line` and `a_file_that_replaced_a_link_is_measured_itself` now expect the imports in the sizes. `a_file_just_over_the_limit_fails` no longer imports the file that is over, so that it still tests one problem.
- **Decided by**: overseer, 2026-12-24.
