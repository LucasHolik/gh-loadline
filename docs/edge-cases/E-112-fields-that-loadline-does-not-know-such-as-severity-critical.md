---
id: E-112
title: "Fields that Loadline does not know, such as `severity: critical` in a bug"
status: open
paths:
  - src/layout.rs
  - src/records.rs
---

`show` and `context` do not print them. Not handled, phase 4 will show whether they are missed.
