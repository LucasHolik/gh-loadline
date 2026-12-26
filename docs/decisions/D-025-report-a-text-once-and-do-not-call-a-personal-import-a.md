---
id: D-025
title: Report a text once, and do not call a personal import a mistake
status: accepted
date: 2026-12-24
paths:
  - src/check.rs
  - src/imports.rs
  - src/repeats.rs
---

- **Context**: in the same sample, 77 of 239 errors repeated a text that already had one, because CLAUDE.md is often a symlink to AGENTS.md or only imports it. The advice for those, to put backticks around the import, would have broken them. All four imports reported as missing were files that Git ignores on purpose, such as `CLAUDE.local.md`.
- **Choice**: a file over its limit gets no error of its own if it is a link to, or loads, another file that has an error, its limit is no stricter, and it would be within its limit without that file. The error of the other file names it, and JSON lists both under `files`. Copies of a text get an error each, because each has to be edited. A missing import that Git ignores is a note.
- **Asking Git**: `git check-ignore --no-index`, once for all missing imports. With the index, one path inside a submodule makes Git refuse them all. It runs no program (E-018).
- **Tests changed**: `the_target_is_measured` in `links_checked_out_as_files` expects one error that names the other three files, instead of four. `files_outside_the_repository_are_named_but_not_read` also expects the advice to correct the path. Tests of the note about large files have sizes to match 25,000 tokens (D-024).
- **Decided by**: overseer, 2026-12-24.
