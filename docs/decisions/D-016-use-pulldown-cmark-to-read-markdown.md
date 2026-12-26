---
id: D-016
title: Use pulldown-cmark to read Markdown
status: accepted
date: 2026-12-24
paths:
  - Cargo.toml
  - src/markdown.rs
---

- **Options**: `pulldown-cmark`, `comrak`, or a small scanner of our own for code and comments.
- **Choice**: `pulldown-cmark` without default features, which adds two small dependencies. It reports where each element is in the source, so imports are searched for in the original text outside code and comments. A scanner of our own would get nested lists and fences wrong. Phase 2 needs it for links.
- **Decided by**: overseer, 2026-12-24.
