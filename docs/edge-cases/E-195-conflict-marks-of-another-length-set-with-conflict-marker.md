---
id: E-195
title: Conflict marks of another length, set with conflict-marker-size
status: accepted
date: 2026-12-26
paths:
  - src/conflicts.rs
---

`check` looks for marks of seven characters, which is what Git writes unless `.gitattributes` says otherwise. People set another length for files that have such lines of their own. Not handled, low priority.
