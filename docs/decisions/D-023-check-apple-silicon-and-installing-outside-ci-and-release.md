---
id: D-023
title: Check Apple Silicon and installing outside CI and Release
status: accepted
paths:
  - .github/workflows/after-release.yml
  - .github/workflows/macos-arm64.yml
---

- **Choice**: `macos-arm64.yml` runs the tests on Apple Silicon, and `after-release.yml` runs every released binary and `gh extension install` on six platforms. Neither can block a merge or hold up a release, because GitHub is short of arm64 macOS runners (D-009). A job that never gets a runner shows as queued or cancelled, never as passed. Session reports say whether these ran.
- **How it starts**: `workflow_run`, because a release made with `GITHUB_TOKEN` starts no other event, and starting it directly would need another permission.
