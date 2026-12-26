---
id: E-191
title: A link in a log to a heading whose text starts with the ID of another entry
status: accepted
date: 2026-12-26
paths:
  - src/logs/moved.rs
---

`import` sends a link such as `#d-002-more` to the record of that ID, not to the heading, because it takes the heading for that of the entry. Not handled, low priority.
