---
id: D-048
title: Files whose IDs are only examples
status: accepted
date: 2026-12-26
paths:
  - src/citations.rs
  - src/config.rs
  - src/next_id.rs
---

- **Context**: tests, generated and vendored files are full of text such as `D-001` that means no record. `check` warned about it with no way to say so, `context` printed records that have nothing to do with the file, and `new` passed over the numbers. Here that was 135 warnings.
- **Choice**: `ignore_ids_in` under `[records]` in `loadline.toml`, a list of paths and globs under the same rules as `[limits]`. An ID in such a file cites nothing, for every command. There is no exception for Markdown, because one rule is easier to remember. Links and sizes are checked as before.
- **What it costs**: a real citation in such a file is lost too. Records that apply there need `paths`. `context` says so if somebody asks about such a file by name.
- **Unit tests here** that have example IDs moved to files of their own, `src/<module>/tests.rs`, so that a glob can name them and the citations in the code beside them still count.
- **Ruled out**:
  - marks around a part of a file: a second thing to learn and to get wrong, which generated and vendored files cannot have, and a format to keep for ever. It can still be added
  - a list of IDs instead of files: the same ID is an example in one file and a citation in another
  - reading only comments, or not reading strings: that needs a parser for each language
  - backticks as in Markdown: in other languages they mean something else, and people cite IDs in them
- **Decided by**: overseer, 2026-12-26.
