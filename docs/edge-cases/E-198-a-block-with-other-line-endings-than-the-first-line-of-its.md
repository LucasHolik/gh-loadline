---
id: E-198
title: A block with other line endings than the first line of its file
status: accepted
date: 2026-12-27
paths:
  - src/block.rs
---

`init` writes the block with the line ending of the first line of the file. If only the endings of the block differ from that, it leaves the block alone. If its blank lines differ too, as in a block of 0.4.0, it writes all of it anew and says that only blank lines were changed, although `git diff` may show every line. Accepted, because no text changes, and a file with two kinds of line endings is rare.
