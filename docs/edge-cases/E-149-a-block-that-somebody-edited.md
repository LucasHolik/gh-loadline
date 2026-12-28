---
id: E-149
title: A block that somebody edited
status: handled
paths:
  - src/block.rs
---

What is between the marks is replaced, and the output says that it differed: the tests that start with `a_block_that_somebody_edited`. If only blank lines differ, it says that instead (D-054). Broken marks are refused: the tests that start with `a_block_without_both_marks`. So is a file that ends in open code: `a_file_that_ends_in_open_code_is_refused`.
