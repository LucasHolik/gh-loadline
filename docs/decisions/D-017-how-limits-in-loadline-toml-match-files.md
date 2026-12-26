---
id: D-017
title: How limits in `loadline.toml` match files
status: accepted
date: 2026-12-24
paths:
  - src/config.rs
  - src/patterns.rs
---

- **Wildcards**: only `*` and `**`. Braces, brackets and `?` would each need their own rules for precedence, escaping and non-English names, and a second line in the config does the same job. Brackets are ordinary characters, because paths such as `app/[id]/notes.md` are common. Braces and `?` are errors that say what to write instead, so a key never silently matches nothing.
- **Precedence**: an exact path, then a glob that names the file, then a glob that names only folders or part of the name. The first version compared only the number of literal characters, so `"packages/frontend/**"` loosened the limit of an AGENTS.md but `"web/**"` did not. Now neither does.
- **Other choices**: binary files are skipped when only a glob matches them, and counted on the last line. A `loadline.toml` that Git ignores still applies, with a note. Problems never suggest raising a limit.
- **Decided by**: overseer, 2026-12-24.
