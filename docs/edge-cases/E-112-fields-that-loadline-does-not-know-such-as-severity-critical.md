---
id: E-112
title: "Fields that Loadline does not know, such as `severity: critical` in a bug"
status: accepted
paths:
  - src/layout.rs
  - src/records.rs
---

They are allowed and never removed, but `show` and `context` do not print them. Not handled, on purpose. Phase 4 was to show whether they are missed, and they were not: none of the 254 records here has one, and a bug says its severity in its text, which is printed. Printing them later would only add to the output.
