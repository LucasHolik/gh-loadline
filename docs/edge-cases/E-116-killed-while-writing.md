---
id: E-116
title: Killed while writing
status: accepted
paths:
  - src/repo/write.rs
---

The old record is always whole. A new record that is empty or cut short, both names of a renamed one, or a `.loadline-*.tmp` may stay. So may only some of the records of a log, and running `import --write` again completes them. Not handled, low priority.
