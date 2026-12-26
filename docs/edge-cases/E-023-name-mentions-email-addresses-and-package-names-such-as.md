---
id: E-023
title: "`@name` mentions, email addresses and package names such as `@scope/name`"
status: handled
paths:
  - src/imports.rs
---

Not reported as broken imports. Neither are globs and placeholders, such as `@src/**/*.md` or `@<name>.md`. Handled: `mentions_are_not_broken_imports`, `globs_placeholders_and_aliases_are_not_broken_imports`.
