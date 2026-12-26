---
id: D-011
title: Use tempfile in tests
status: accepted
date: 2026-12-24
paths:
  - Cargo.toml
  - tests/common/mod.rs
---

- **Choice**: `tempfile`, for tests only. It gives each test its own folder and removes it even when the test fails. The standard library has no safe equivalent.
- **Decided by**: overseer, 2026-12-24.
