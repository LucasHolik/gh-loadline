---
id: E-197
title: An imported record that Prettier would reformat
status: handled
date: 2026-12-27
paths:
  - src/logs/split.rs
  - src/logs/moved.rs
---

Found with Prettier 3.10.3 on logs that pass its check. It then changed some of the records that `import --write` makes from them, in two ways:

- The entry is an item of a list, and a nested list, a code block or a quote follows its text without a blank line. Prettier wants none there inside the item, but wants one in the record, where the text is no longer in a list.
- A link in a table was corrected for its new place, so its column is wider and Prettier aligns the table again.

The Markdown means the same, and no command changes the records back, so one run of `prettier --write` settled it. Since 0.4.2, `import` writes them as Prettier would (D-055): `blocks_of_an_item_get_a_blank_line_between_them` and `a_table_that_was_aligned_is_aligned_again`. A third way was found on the way there, a blank line between two definitions of links: `an_added_definition_joins_those_at_the_end`. E-200 has what is left.
