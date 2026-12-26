---
id: E-055
title: crates.io answering with an index from before a publish
status: handled
paths:
  - .github/scripts/published-commit.sh
  - .github/workflows/release.yml
---

It may be ten minutes old. A second commit with the same version then does nothing if the release exists. If only the tag exists, it stops, and says to wait before deleting the tag. If neither shows yet, the run goes on until crates.io refuses the duplicate. Handled in `release.yml`.
