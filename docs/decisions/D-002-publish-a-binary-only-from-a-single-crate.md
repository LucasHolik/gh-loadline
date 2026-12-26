---
id: D-002
title: Publish a binary only, from a single crate
status: accepted
date: 2026-12-24
paths:
  - Cargo.toml
---

- **Options**: a library with a thin binary, a workspace, or one binary crate.
- **Choice**: one binary crate with internal modules. A public library would be an interface to keep stable that nobody has asked for. A library target can be added later without breaking anyone.
- **Decided by**: overseer, 2026-12-24.
