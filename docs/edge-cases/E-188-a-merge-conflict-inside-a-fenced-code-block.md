---
id: E-188
title: A merge conflict inside a fenced code block
status: accepted
date: 2026-12-26
paths:
  - src/conflicts.rs
---

`check` does not report it, because it cannot be told from an example. Neither does it if the conflict starts in the block and ends below it, which happens when both sides change the last lines of a block and the text after it. Not handled on purpose (D-050).
