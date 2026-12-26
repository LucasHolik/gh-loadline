---
id: E-085
title: A mistyped `folder` in `[records.<type>]`
status: handled
paths:
  - src/config.rs
  - src/records.rs
---

A note says that no file is in it. Any file there, such as a README, silences it. It also appears if a sparse checkout left the folder out. Handled: `a_folder_for_records_without_any_file_is_a_note`.
