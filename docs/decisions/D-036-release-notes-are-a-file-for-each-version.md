---
id: D-036
title: Release notes are a file for each version
status: accepted
date: 2026-12-25
paths:
  - .github/scripts/check-release-notes.sh
  - .github/workflows/ci.yml
  - .github/workflows/release.yml
  - docs/releases/**
---

- **Choice**: `docs/releases/v<version>.md`, in the same PR as the version, so notes of an older version can never be released by mistake. The release job reads the file from the released commit through GitHub's API, so a re-run days later has the same text, and that job still runs no code from the repository.
- **A script** checks what the commit holds, not the disk: a real file, in UTF-8, not blank, and at most 125,000 bytes, because GitHub refuses more, and would do so only after the crate is published. `ci.yml` runs it on every PR with a new version, and `release.yml` before anything is built.
- **GitHub's own list** of pull requests is dropped, because internal titles do not help users. The notes link to the comparison of the two versions.
- **Decided by**: overseer, 2026-12-25.
