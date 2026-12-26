---
id: E-082
title: Records next to a log that has not been imported
status: handled
paths:
  - src/next_id.rs
---

`new` never gives out an ID that the log here uses: `it_is_above_what_a_log_mentions`. With a `[records]` table, managed documents that cite entries of the log get errors, so the table should come after `import`, whose output says so. Handled as far as that goes: `following_every_step_makes_check_pass`.
