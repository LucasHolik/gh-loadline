---
id: D-022
title: How the binaries are built
status: accepted
date: 2026-12-24
paths:
  - .github/workflows/binaries.yml
---

- **Choice**: static musl on Linux, so that they run on old and minimal distributions. A static C runtime on Windows, so that nothing else has to be installed. macOS 10.12 on Intel and 11.0 on Apple Silicon at the oldest, which are Rust's own limits. The Apple Silicon binary is cross-compiled on Intel (D-009), and its signature is checked.
- **Actions**: extends D-007 with `actions/upload-artifact` and `actions/download-artifact`, from GitHub itself and pinned. Jobs cannot pass files without them.
- **Rehearsal**: pull requests that change how the binaries are built, which includes every version change, run the same jobs as a release, without credentials.
- **Decided by**: overseer, 2026-12-24.
