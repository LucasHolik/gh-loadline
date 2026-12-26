---
id: E-184
title: A record that exists and should supersede another
status: accepted
date: 2026-12-26
paths:
  - src/new.rs
---

Only `new --supersedes` does it by itself. Otherwise it takes an edit in two files, which `check` then verifies. Not handled, low priority: it happened twice here, after the logs were imported.
