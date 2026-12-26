---
id: D-027
title: What counts as a record, and when `check` looks
status: accepted
date: 2026-12-24
paths:
  - src/config.rs
  - src/records.rs
---

- **Context**: many repositories already have a `docs/decisions` folder in another format, and `check` must never start to fail in one that has not asked for more than size limits. But a malformed record must not be skipped in silence either.
- **ID**: the prefix of a type, a hyphen and three or more digits.
- **Record**: a Markdown file in the folder of a type, or below it, that starts with a line `---` and has either a name that starts with an ID or a line `id:` in its frontmatter whose value starts with the prefix and a hyphen. That line is found in the text, before any YAML is read, so a mistake elsewhere cannot hide a record. `id: D-12` is therefore a record with an invalid ID. Files whose names start with `_`, and all others, are left alone.
- **`check`** validates records, citations and links only if `loadline.toml` has a `[records]` table, which may be empty. Without it, `check` gives one note that there are records it does not check, and how to turn that on. This replaces "with a config or records" in the specification. With the table, a file whose name starts with an ID but that has no frontmatter is an error.
- **`context`, `show`, `status` and `new`** need no table.
- **Alternatives**: checking wherever records exist, which could fail a repository whose other tool uses `id: D-001`, or making the errors warnings there, which would give one kind of finding two severities (D-019).
- **Decided by**: overseer, 2026-12-24.
