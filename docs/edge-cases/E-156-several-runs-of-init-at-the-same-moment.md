---
id: E-156
title: Several runs of `init` at the same moment
status: handled
paths:
  - src/init.rs
  - src/repo/write.rs
---

One finishes, and the others exit with 2 and have changed nothing. A run may also read a file that another has created and not yet filled, and then exits with 2. Handled, see B-007: `runs_at_the_same_moment_do_no_harm`. With pauses put in to provoke it, 1 to 2 of 100 groups of four runs still left a file out, which the next run writes, or a baseline that is too small, so that `check` fails. Without pauses, none of 1,250 did. Not handled further, low priority, because it needs a lock.
