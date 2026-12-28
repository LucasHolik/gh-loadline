---
id: E-202
title: A table with tens of thousands of columns in a debug build
status: accepted
date: 2026-12-28
paths:
  - src/markdown.rs
---

With 50,000 columns and 3,000 short rows, an assertion in `pulldown-cmark` 0.13.6 fails in a debug build, and Loadline panics. Release builds read the same file without trouble, and those are what people install. Accepted, because no real table is like that.
