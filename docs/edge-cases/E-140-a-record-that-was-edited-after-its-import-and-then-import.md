---
id: E-140
title: A record that was edited after its import, and then `import` again
status: handled
paths:
  - src/logs.rs
  - src/logs/preview.rs
---

Refused, because the texts differ, and the message has a way out for each case: the record was corrected, the log is right, or they are different things. The second also covers a record that was cut short because the first run was killed. Handled: `a_record_with_another_text_is_a_clash`, `a_record_that_was_corrected_after_the_import_can_leave_the_log`.
