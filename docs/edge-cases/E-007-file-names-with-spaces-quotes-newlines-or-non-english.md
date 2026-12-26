---
id: E-007
title: File names with spaces, quotes, newlines or non-English characters
status: handled
paths:
  - src/repo.rs
---

Shown correctly. Git output is read with `-z`, so Git's own quoting never appears. Handled: `file_names_may_have_spaces_quotes_and_non_english_characters`, `file_names_may_be_any_bytes`, `file_names_cannot_break_the_report`.
