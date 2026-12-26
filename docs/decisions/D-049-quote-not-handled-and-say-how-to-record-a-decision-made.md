---
id: D-049
title: Quote every sentence that begins with "Not handled", and say how to record a decision already made
status: accepted
date: 2026-12-26
paths:
  - src/block.rs
  - src/logs/preview.rs
  - src/logs/status.rs
---

- **Context**: `import --status handled` gave 74 edge cases of this repository a wrong status, and quoted 2 of them, because D-045 looks at the start of a line and theirs came later in it. And `new decision` starts as `open`, although most decisions are written down when they are made, which the block did not say.
- **Quoting** (adds to D-045): a sentence that begins with "Not" and a word for a status is quoted wherever it stands. Few sentences say that of anything else, and it denies the very status that `--status` gives.
- **Ruled out**: a status for each entry on the command line. Whoever reads the quotes can correct the records afterwards, and a list of 178 choices is no easier to write than that. Reading "Not handled" as a status of its own was ruled out too, because no built-in type has one word for it: it was `open` twice here and `accepted` 72 times.
- **The block** shows `--status accepted` in its command for a decision. A bug and an edge case start as `open`, which is right for most of them.
- **Ruled out**: `accepted` as what `new decision` starts with. It would change what a command does for everyone who uses it, and types of one's own have no such word that Loadline could know.
- **Decided by**: overseer, 2026-12-26.
