---
id: E-051
title: A half-finished release after the workflow files on main have changed
status: accepted
paths:
  - .github/workflows/**
---

GitHub does not let a workflow tag a commit whose workflow files differ from those on main. The error says to push the tag by hand or release a new version. Do not merge workflow changes until a release has finished.
