---
id: D-007
title: Keep CI free of unnecessary actions
status: accepted
date: 2026-12-24
paths:
  - .github/workflows/**
---

- **Choice**: use only `actions/checkout`, pinned to a commit SHA, and the Rust toolchain already on the runners. No cache action, because the build is small and each third-party action is code to trust.
- **Decided by**: overseer, 2026-12-24.
