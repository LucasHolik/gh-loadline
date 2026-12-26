---
id: E-119
title: stdout that is closed, as with `>&-`
status: accepted
paths:
  - src/main.rs
---

Rust opens it as `/dev/null`, so the path is lost and nothing says so. A stdout that fails is noticed. Not handled, low priority.
