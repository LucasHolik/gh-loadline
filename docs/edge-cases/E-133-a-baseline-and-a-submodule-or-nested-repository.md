---
id: E-133
title: A baseline and a submodule or nested repository
status: handled
paths:
  - src/baseline.rs
---

An import that leads into one, but to no file, has an unknown size, because the submodule may not be checked out or may be at another commit. The entry of the file that has the import stays, and `loadline baseline` says why. Handled: `a_file_with_an_import_in_a_submodule_that_is_not_checked_out`. An entry for a file inside one is never needed, checked out or not, because Loadline does not check those files. Handled: `a_file_in_a_submodule_needs_no_entry`.
