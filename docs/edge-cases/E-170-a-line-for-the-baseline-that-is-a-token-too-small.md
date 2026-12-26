---
id: E-170
title: A line for the baseline that is a token too small
status: accepted
paths:
  - src/init/claude.rs
---

A step gives the line for a CLAUDE.md that is too long, and a later step of the same run adds backticks to a file that it loads. `check` then says what to do. Not handled, low priority.
