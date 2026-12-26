---
id: E-148
title: A second `init` with a file that went over its limit in between
status: handled
paths:
  - src/init.rs
---

It keeps its error, and the output says that `init` does not excuse it. Handled: `a_file_that_became_too_long_between_two_runs_gets_no_entry`, `an_error_from_before_is_not_hidden`. A block that has grown gets room, and nothing else does: `a_block_that_has_grown_gets_room_and_nothing_else_does`.
