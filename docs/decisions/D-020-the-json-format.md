---
id: D-020
title: The JSON format
status: accepted
date: 2026-12-24
paths:
  - docs/json.md
  - src/json.rs
  - src/main.rs
---

- **Choice**: with `--json`, stdout holds exactly one JSON object whenever the command line was valid, even if the check could not run, so a reader never has to parse prose or an empty answer. The error also goes to stderr, for logs that keep only that. It is an object, like a finding, so that it can gain fields. `version` is raised only if a field or kind is removed or changes meaning. New ones may appear without it.
- **Paths and safety**: paths are exact rather than escaped for reading, so that they can be used. Characters that could alter a terminal are written as JSON `\u` escapes, which changes nothing for a parser. Bytes that are not Unicode become replacement characters.
- **Writing it**: a small writer of our own, because `serde_json` would not escape those characters and the format is only strings, whole numbers, lists and objects. `serde_json` is a dependency of the tests only, as an independent reader.
- **Decided by**: overseer, 2026-12-24.
