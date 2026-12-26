---
id: E-142
title: Two runs of `import --write` at the same moment
status: handled
paths:
  - src/logs/create.rs
---

There is no lock. One may fail and undo its part, or find part of the records there. No file is lost, and running it again completes them. Handled: `runs_at_the_same_moment_do_not_harm_each_other`, `runs_at_the_same_moment_keep_the_entries_of_long_records`. If there is a baseline and every record is over its limit, the entries may be missing afterwards. `check` then fails, and says which. Not handled further, low priority.
