---
id: D-039
title: How a log becomes records
status: accepted
date: 2026-12-25
paths:
  - src/logs.rs
  - src/logs/**
---

- **Principle**: a wrong status, title or date that looks right is worse than none, so nothing is guessed, and what is not understood is listed with its lines and the reason. Every line of the log is in one record, or in the list of what none has.
- **Entry**: a heading or a list item that starts with an ID of a known type, after a box to tick if there is one. A heading's entry ends at the next entry, or at a heading that is no deeper. An item's ends where Markdown ends the item. Something else before the ID, such as an emoji, makes it no entry, and it is listed. Each such ID is named once, where it is most like an entry, so that an index above does not hide it. If an ID has a heading, items that start with it only mention it, as in a table of contents.
- **Title**: loses one full stop or colon at its end. If it cannot hold what the line says, because of a link, a ticked box or more than 200 characters, the record's text starts with the whole original.
- **Text**: the bytes of the log. Only the indent of a list item is removed, by columns, because it would turn text into code.
- **Status**: the nearest heading above that is a status of the type. Parents count, so that `## Open` with `### Storage` below it gives `open`. The price is that `## Accepted` with `### Deprecated` below it gives `accepted`. `Closed` gives `accepted` or `fixed`, but only directly above the entry and only for decisions and bugs, because it does not say how something was closed.
- **Date**: only from a line with a label such as `Date` or `Decided by`, with nothing after the date, or from a first line that is only a date, and only if no other line has one. Lines in code, HTML and nested items do not count. `Date due` or `Found in: 1.2 (2024-01-01)` is not the date of the record.
- **No entries**: exit code 2, as for `renumber` with a file that is not a record, because nothing that was asked can be done.
- **Decided by**: overseer, 2026-12-25.
