---
id: E-050
title: A release that fails half way
status: handled
paths:
  - .github/workflows/release.yml
---

Re-running the failed jobs, or all jobs, finishes it, and changes nothing if it is complete (D-021). Handled in `release.yml`, and tried against stand-ins for crates.io and GitHub. No committed test.
