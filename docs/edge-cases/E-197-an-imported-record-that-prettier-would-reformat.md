---
id: E-197
title: An imported record that Prettier would reformat
status: open
date: 2026-12-27
paths:
  - src/logs/split.rs
  - src/logs/moved.rs
---

Found with Prettier 3.10.3 on logs that pass its check. It then changes some of the records that `import --write` makes from them, in two ways:

- The entry is an item of a list, and a nested list, a code block or a quote follows its text without a blank line. Prettier wants none there inside the item, but wants one in the record, where the text is no longer in a list.
- A link in a table was corrected for its new place, so its column is wider and Prettier aligns the table again.

The Markdown means the same, and no command changes the records back, so one run of `prettier --write` settles it. To be decided by the user: whether `import` should write such records as Prettier would, although D-040 keeps the text of an entry as it is.
