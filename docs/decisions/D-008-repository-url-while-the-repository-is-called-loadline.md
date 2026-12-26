---
id: D-008
title: Repository URL while the repository is called `loadline`
status: superseded
date: 2026-12-24
---

- **Context**: the specification expects `gh-loadline`, which `gh extension install` needs. The repository is currently called `loadline`.
- **Choice**: use the current URL in package metadata. GitHub redirects old URLs after a rename, so nothing published breaks. Renaming is left to the user, because it affects their existing clones. The README must not offer the gh route until the name is right and binaries exist.
- **Decided by**: overseer, 2026-12-24.
