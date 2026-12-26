---
id: D-051
title: A README for strangers, and the reference in docs
status: accepted
date: 2026-12-26
paths:
  - README.md
  - docs/reference.md
---

- **Context**: the README had 5,100 tokens, nearly all of them reference. Somebody who had never heard of Loadline had to read about wildcards before seeing what it is for.
- **Choice**: the README has the problem, one example, who it is for, the first three commands, CI and the hook. Every rule moves to `docs/reference.md`, with the text as it was. What was planned, with links to the rough plan and the specification, is gone, because the roadmap ends with this phase. Both have a limit in `loadline.toml`, so that the README stays short and the links in the reference are checked.
- **Links** in the README are absolute, because crates.io shows it too. The headings "Records" and "Files that are too long already" stay, because the notes of 0.2.0 and 0.3.0 link to them.
- **How it was tested**: agents with nothing but the README. Two set up a repository to the letter, one with long files and logs and one from nothing, and tried its claims one by one. Two others read it once and said what they did not understand. Both that set up a repository reached a passing `check`. What they had to guess is now in the text: an existing CLAUDE.md, prefixes such as `BUG`, how `paths` look, and what `check` fails on. The workflow ran on GitHub in a throwaway branch, with 0.3.0.
- **The examples are real output**, and were compared with that of the binary.
- **Ruled out**: moving installation by hand, `import` and the baseline out of the README completely. The first moved, the other two stay as one paragraph each, because they decide whether somebody with an old repository can start.
- **Decided by**: overseer, 2026-12-26.
