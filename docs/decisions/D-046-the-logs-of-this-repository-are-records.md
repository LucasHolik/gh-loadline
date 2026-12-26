---
id: D-046
title: The logs of this repository are records
status: accepted
date: 2026-12-26
paths:
  - docs/decisions/**
  - docs/bugs/**
  - docs/edge-cases/**
  - src/logs.rs
  - tests/import.rs
  - tests/import_write.rs
---

- **Context**: `docs/decisions.md`, `docs/bugs.md` and `docs/edge_cases.md` were imported with the released 0.3.0, as a stranger would, and deleted.
- **Statuses**: all edge cases were imported as `handled`, and a script then corrected 74 of the 178. One whose main case is not handled is `accepted` (D-035), and E-112 and E-124 are `open`. If only a rest is not handled, it is `handled`. Of those without the usual words, E-051, E-057, E-064 and E-101 are `accepted`, because they describe something that stays as it is, and E-033, E-091, E-099 and E-149 are `handled`, because a test covers them.
- **The topics of the edge cases**, such as "Reading files", are dropped. They grouped a long file for somebody who read all of it. `paths` say more exactly where a record applies, no command prints a field that Loadline does not know (E-112), and a topic would be one more thing to choose for each new record.
- **Tests**: three tests read the logs, because they were the largest real ones at hand. They now write the logs again from the records, import those and compare. A copy of the logs as a fixture was ruled out: its IDs count as citations, so `status` would no longer count the records that nothing leads to.
- **What the tests cannot take**, because a log could not hold it or `import` reads it otherwise, so write such a record in another way:
  - a line that is only a status, such as `Status: open`, and differs from the record's own
  - a second line with a date, such as `Date: 2026-01-01`, or a digit in the name after "Decided by"
  - a heading underlined with `---`
  - a title that ends in ` #` or has a link
  - a list indented by tabs in an edge case
- **Decided by**: overseer, 2026-12-26.
