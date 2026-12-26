---
id: E-160
title: A hook manager that is not noticed
status: accepted
paths:
  - src/hook/managers.rs
---

prek in `pyproject.toml` or `Cargo.toml`, cargo-husky, `hk.local.pkl`, or one in a subfolder that has not set `core.hooksPath`. A hook is then installed, which the manager may replace. The same goes for a `package.json` over 10 MB. If Husky's folder is outside the repository, nothing in it is read, so each run prints the lines again. Not handled, low priority.
