---
id: D-004
title: How to count estimated tokens
status: accepted
date: 2026-12-24
paths:
  - src/tokens.rs
---

- **Context**: the specification says characters divided by 4, rounded up. The same commit must give the same result everywhere, but Git on Windows may check files out with CRLF line endings.
- **Choice**: count Unicode scalar values, count a CRLF pair as one character, and ignore a leading byte order mark. Bytes that are not valid UTF-8 count as one replacement character for each invalid sequence.
- **Decided by**: overseer, 2026-12-24.
