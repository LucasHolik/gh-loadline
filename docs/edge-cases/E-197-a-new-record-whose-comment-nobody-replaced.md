---
id: E-197
title: A new record whose comment nobody replaced
status: accepted
date: 2026-12-26
paths:
  - src/new.rs
  - src/records.rs
---

`new` writes a comment that says what to write, and `check` passes if it is still there. Not handled, on purpose: a team can have any template, so Loadline cannot tell a comment that was left from one that was meant. It shows in review, and in what `context` prints.
