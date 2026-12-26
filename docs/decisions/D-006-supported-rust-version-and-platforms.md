---
id: D-006
title: Supported Rust version and platforms
status: accepted
date: 2026-12-24
paths:
  - .github/workflows/ci.yml
  - Cargo.toml
---

- **Choice**: edition 2024, with a declared minimum of Rust 1.88, because `globset`, which phase 1 is expected to need, requires it. CI checks that version as well as stable. Raising it is allowed in any minor release. Loadline targets Linux, macOS and Windows on amd64 and arm64, and CI tests each operating system.
- **Decided by**: overseer, 2026-12-24.
