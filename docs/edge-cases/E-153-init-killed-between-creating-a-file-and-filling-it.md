---
id: E-153
title: "`init` killed between creating a file and filling it"
status: accepted
paths:
  - src/init.rs
---

The file is empty, so every command stops with exit code 2 and says what is missing. After `version = 1` is added to an empty baseline as told, `init` no longer accepts files that are too long. Deleting the empty file is better. Not handled, low priority.
