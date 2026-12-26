---
id: E-003
title: Very large files
status: handled
paths:
  - src/imports.rs
  - src/repo.rs
---

At most 10 MiB of a file is ever read, and imports are searched one file at a time. A larger text file is an error if it has a limit or is imported, because its size is unknown. Handled: the tests in `files_too_large_to_read` and `the_largest_size_allowed_is_read`.
