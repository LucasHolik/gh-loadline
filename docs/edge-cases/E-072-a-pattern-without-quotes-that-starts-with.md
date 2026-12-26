---
id: E-072
title: A pattern without quotes that starts with `*`
status: handled
paths:
  - src/frontmatter.rs
---

YAML reads `- **/x.md` as an alias and fails. The error says to put quotes around it. Handled: `frontmatter_that_is_not_valid_names_the_line`.
