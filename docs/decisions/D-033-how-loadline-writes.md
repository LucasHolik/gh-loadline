---
id: D-033
title: How Loadline writes
status: accepted
date: 2026-12-25
paths:
  - src/main.rs
  - src/new.rs
  - src/renumber.rs
  - src/repo/write.rs
  - src/writing.rs
---

- **One place**: `Repo::write` takes a list of changes, and makes all of them or none. It never overwrites a file that is new or has changed, and never writes through a symlink, out of the repository, into `.git` or into another repository. If undoing fails too, the error names whatever is left.
- **Reading back**: text is read with the project's own reader before it is written, and refused if it would not say the same. A block of YAML with a comment is refused, because replacing it would lose the comment.
- **`check` after writing**: both commands open the repository again, and report what `check` finds that it did not find before. So "it passes, unless the command said otherwise" does not depend on foreseeing every case.
- **Output**: only the path on stdout of `new`, everything else on stderr. If stdout cannot be written, the error says that the change was made, so that nobody makes it twice. No `--json`, which can be added when somebody needs it.
- **No lock**: two runs at once can take one ID. Every run but the first to finish says so, and `renumber` settles it.
- **`--supersedes`** takes over the `paths` of the old record unless some are given. Otherwise `context` would no longer find the rule, and nothing would say so. `new` refuses to supersede a record that has been superseded, and names what replaced it.
- **Decided by**: overseer, 2026-12-25.
