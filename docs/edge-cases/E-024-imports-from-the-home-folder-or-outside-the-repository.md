---
id: E-024
title: Imports from the home folder or outside the repository
status: handled
paths:
  - src/imports.rs
---

Never read. Named in the output as not counted. Absolute paths are named only when they end in `.md`, because `@/components/x` is a common alias in code. Paths in the home folder are named when they end in `.md` or start with `@~/.`. Handled: `files_outside_the_repository_are_named_but_not_read`.
