---
id: E-054
title: An older release finished after a newer one
status: handled
paths:
  - .github/workflows/after-release.yml
  - .github/workflows/release.yml
---

It does not become the latest, which is what gh installs, and `after-release.yml` does not check it. Handled in `release.yml`.
