---
id: D-021
title: A version belongs to the commit it was published from
status: accepted
date: 2026-12-24
paths:
  - .github/scripts/published-commit.sh
  - .github/workflows/release.yml
---

- **Context**: a release has three steps that can fail apart: the crate, the tag and the GitHub release. 0.0.1 was published before tags existed, so comparing only version numbers would have tagged a later commit as 0.0.1.
- **Choice**: `cargo publish` records the commit inside the crate. The release workflow reads it from crates.io, and only that commit can be tagged as the version or finish its release. Every other commit with the same version does nothing, and says so. The crate goes first, because it is the step that cannot be undone, and the release appears complete or not at all.
- **Decided by**: overseer, 2026-12-24.
