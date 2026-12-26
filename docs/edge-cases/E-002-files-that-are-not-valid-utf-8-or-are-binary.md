---
id: E-002
title: Files that are not valid UTF-8, or are binary
status: handled
paths:
  - src/json.rs
  - src/measure.rs
---

Never a crash. An entry file is still estimated: `a_binary_entry_file_is_still_estimated`. Other binary files are skipped, noted or ignored (E-028, E-042), and bytes that are not Unicode are replaced in JSON: `bytes_that_are_not_unicode_are_replaced`. Handled.
