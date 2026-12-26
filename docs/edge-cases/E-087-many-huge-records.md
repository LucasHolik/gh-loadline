---
id: E-087
title: Many huge records
status: handled
paths:
  - src/frontmatter.rs
  - src/records.rs
---

Only the start of each is kept: `many_huge_records_do_not_fill_the_memory`. Memory still grows with the frontmatter, by up to 3 MB for a hostile record with 32,000 paths. Not handled further, low priority.
