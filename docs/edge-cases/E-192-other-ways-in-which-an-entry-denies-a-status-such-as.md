---
id: E-192
title: Other ways in which an entry denies a status, such as Unhandled
status: accepted
date: 2026-12-26
paths:
  - src/logs/status.rs
---

"Not currently fixed", "Unhandled" and "Still to do" are not quoted when they come later in a line. Each form that is read leads to the next one, so only "Not" and "Not yet" are (D-045, D-049). Not handled on purpose.
