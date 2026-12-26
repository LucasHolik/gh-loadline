---
id: E-164
title: A script of somebody's own that mentions `loadline check` without running it
status: accepted
paths:
  - src/hook/managers.rs
---

such as in an `echo`, in a comment after another command, or after an `exit`, or that ignores the result, as in `loadline check || true`. It counts as running it. Not handled, low priority.
