---
id: D-029
title: What counts as a citation or a broken link
status: accepted
date: 2026-12-24
paths:
  - src/citations.rs
  - src/links.rs
  - src/references.rs
---

- **Citation**: an ID as a whole word. A hyphen and a letter may follow, because `docs/decisions/D-012-keep.md` in a comment does cite D-012, but not a hyphen and a digit, as in `B-737-800`. Code in Markdown does not count, nor does any word in backticks.
- **IDs that no record has**: not reported in the text of a link that has the same ID in its destination, in a destination, or in a web address. The first two would repeat a broken link, and the last means another project.
- **Two kinds** for a missing record, `citation-missing-in-document` (error) and `citation-missing-elsewhere` (warning), because a kind has one severity (D-019).
- **Links go by what Git lists**, not by the disk, so that every platform agrees. A file that Git ignores is missing for everyone else, so a link to it is broken. Files that a sparse checkout left out exist. Links into submodules and nested repositories are not checked, and neither are templates (`_*.md` in the folder of a type).
- **Superseded with no known replacement**: no warning, because the record already has an error.
- **Shared patterns**: limits and records use one module, so a key in `[limits]` over 4,096 bytes is now an error, and the advice about a slash at the end no longer mentions limits.
- **Tests changed**: `records_of_every_type_can_pass` and `five_thousand_records_are_checked_quickly` gained the files that their patterns name, because a pattern that matches nothing is now an error.
- **Decided by**: overseer, 2026-12-24.
