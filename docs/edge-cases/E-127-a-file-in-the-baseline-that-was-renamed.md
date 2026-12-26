---
id: E-127
title: A file in the baseline that was renamed
status: handled
paths:
  - src/baseline/renamed.rs
  - src/renumber.rs
---

The new path is an error, because it has no entry, and the old entry is a warning that names the new path. Changing the path by hand keeps the number. Handled: `a_renamed_file_is_named_next_to_its_old_entry`, `the_files_of_a_renamed_folder_are_each_named_once`. One that also grew is named too, if the grounds are strong enough (D-041): `a_renamed_file_that_grew_is_named_and_can_be_put_right`, `a_file_with_another_name_is_named_only_if_its_size_is_nearly_the_same`. A file that was deleted, next to an unrelated new one with the same name, is offered as well, so the message says "If". So is the other record with the old ID, if one without a title in its name, such as `D-007.md`, was renumbered, or one whose size differs from its entry by over 5%. Not handled, low priority: `renumber` could move the entry itself, because it knows both paths.
