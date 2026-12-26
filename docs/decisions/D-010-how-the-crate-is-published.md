---
id: D-010
title: How the crate is published
status: accepted
date: 2026-12-24
paths:
  - .github/workflows/release.yml
---

- **Choice**: `release.yml` runs on every push to main and stops at once unless `Cargo.toml` has a version that crates.io lacks. It uses `CARGO_REGISTRY_TOKEN` while that secret exists, and trusted publishing when it does not, so deleting the secret is the whole switch. Version 0.0.0 is never published.
- **Reason**: trusted publishing needs no stored credential, but only works for a crate that already exists. The package is built in a job without credentials, and published with `--no-verify` in one that has them, so no dependency's build script runs near the token.
- **Decided by**: overseer, 2026-12-24.
