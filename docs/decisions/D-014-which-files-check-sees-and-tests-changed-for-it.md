---
id: D-014
title: Which files `check` sees, and tests changed for it
status: accepted
date: 2026-12-24
paths:
  - src/repo.rs
---

- **Choice**: files that Git tracks, or that are untracked and not ignored. `GIT_INDEX_FILE` is dropped along with `GIT_DIR` (extends D-012), because a hook's temporary index would hide files. An ignored entry file is left out, because it differs between machines.
- **Tests changed**: `a_subfolder_gives_the_same_result` and `no_entry_files_is_fine`, because nested files now count and the message says so. `something_other_than_a_file_is_a_problem` now commits the file before replacing it with a socket, because Git never lists an untracked one. Its assertions are the same.
- **Decided by**: overseer, 2026-12-24.
