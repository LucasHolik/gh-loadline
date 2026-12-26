---
id: E-080
title: Links with percent-encoding, spaces, brackets or a different letter case
status: handled
paths:
  - src/links.rs
---

Read as GitHub does. A link that differs only in case is broken, because it is on GitHub and Linux. Handled: `links_that_lead_to_files_are_fine`, `a_link_in_the_wrong_case_is_broken_everywhere`.
