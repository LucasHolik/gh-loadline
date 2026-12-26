---
id: E-157
title: A CLAUDE.local.md that another entry file imports
status: accepted
paths:
  - src/init/claude.rs
  - src/init/table.rs
---

Adding the line that a step prints may take that file over its entry, and the step does not say so. Not handled, low priority. Neither is a `[records]` table that was written by hand before the logs were imported: `init` then does not name them. The note of `check` names `loadline init` instead of the table for that reason.
