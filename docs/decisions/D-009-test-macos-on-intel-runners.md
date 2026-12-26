---
id: D-009
title: Test macOS on Intel runners
status: accepted
date: 2026-12-24
paths:
  - .github/workflows/**
---

- **Context**: GitHub is short of arm64 macOS runners. On 2026-12-24 a `macos-latest` job here waited 15 minutes and was cancelled without starting, and other projects have reported the same since November. A missing runner would block every merge and release.
- **Choice**: run the macOS tests on `macos-26-intel`, a standard runner that is free for public repositories. Loadline has no code that depends on the processor, so this still covers how macOS behaves. Return to `macos-latest` when its queue is reliable.
- **Decided by**: overseer, 2026-12-24.
