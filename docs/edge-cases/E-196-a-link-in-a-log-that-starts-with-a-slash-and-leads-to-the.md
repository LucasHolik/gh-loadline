---
id: E-196
title: A link in a log that starts with a slash and leads to the log
status: accepted
date: 2026-12-26
paths:
  - src/logs/moved.rs
---

Such as `/docs/log.md#context`. `import` neither corrects nor lists it, so it breaks without a word when the log is deleted. `check` does not look at links that start with a slash either (D-029). Not handled, low priority.
