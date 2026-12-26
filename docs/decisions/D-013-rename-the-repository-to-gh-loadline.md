---
id: D-013
title: Rename the repository to `gh-loadline`
status: accepted
date: 2026-12-24
supersedes:
  - D-008
paths:
  - Cargo.toml
  - README.md
---

- **Context**: completes D-008. `gh extension install` accepts only repositories whose names start with `gh-`.
- **Options**: keep `loadline` and do without the gh route, or rename. The user considered both.
- **Choice**: rename, done on 2026-12-24. The crate and the command stay `loadline`. Cloud sessions cannot change repository settings, so the user does it by hand. GitHub redirects the old address, and a session started under the old name keeps using it.
- **Order**: rename before setting up trusted publishing on crates.io, which is tied to the repository name.
- **Decided by**: the user, 2026-12-24.
