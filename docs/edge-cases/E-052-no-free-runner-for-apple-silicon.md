---
id: E-052
title: No free runner for Apple Silicon
status: handled
paths:
  - .github/workflows/after-release.yml
  - .github/workflows/macos-arm64.yml
---

The job waits, holding nothing up. GitHub may give up on it after 15 minutes or more, and then shows the job as cancelled and the run as failed, though no test ran (D-023). Handled: its own workflows, which say so.
