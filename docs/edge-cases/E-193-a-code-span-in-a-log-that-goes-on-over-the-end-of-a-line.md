---
id: E-193
title: A code span in a log that goes on over the end of a line
status: accepted
date: 2026-12-26
paths:
  - src/logs/status.rs
---

The rules for a status at the start of a line count backticks in that line alone, so what follows such a span may be read as code, or code as text, and a quote is missing or too many. Sentences with "Not" go by the Markdown parser. Not handled further, low priority.
