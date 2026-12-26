---
id: E-071
title: "A title with a hash, such as `title: Fix #12`"
status: handled
paths:
  - src/frontmatter.rs
  - src/records.rs
---

YAML silently reads only `Fix`. A warning names what was lost. Handled in `check`: `a_title_cut_at_a_hash_is_a_warning`. When writing: the same test as E-070.
