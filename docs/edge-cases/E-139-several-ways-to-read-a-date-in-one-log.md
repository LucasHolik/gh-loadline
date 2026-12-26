---
id: E-139
title: Several ways to read a date in one log
status: accepted
paths:
  - src/logs/split.rs
---

A date in a nested item counts only if it is not further in than the text of the entry, so one below `- ` with four spaces does not, while one with two does. Not handled, low priority.
