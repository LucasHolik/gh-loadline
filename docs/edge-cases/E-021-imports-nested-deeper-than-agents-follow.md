---
id: E-021
title: Imports nested deeper than agents follow
status: handled
paths:
  - src/check.rs
  - src/imports.rs
---

Claude Code stops after four hops. Files beyond that are not counted, and the output says so. Handled: `four_imports_in_a_row_are_followed_and_a_fifth_is_not`, `the_shortest_route_to_a_file_counts`.
