---
id: D-024
title: The default limits, tested on real repositories
status: accepted
date: 2026-12-24
paths:
  - src/check.rs
  - src/config.rs
---

- **Evidence, 2026-12-24**: 248 public repositories with agent files, mostly large and well known, with 1,547 distinct entry files. Half are under 900 tokens with their imports, and a tenth are over 4,000. That is 28% of the repositories, or 18% counting only files at the top. The typical file that is over is far over, at about 6,400.
- **Entry files**: keep 4,000. A higher limit mostly spares files that are plainly too long. Claude Code advises under 200 lines, and files of that length in the sample are about 3,000 tokens.
- **Large Markdown files**: a note from 25,000 tokens, which was the most that Claude Code's reading tool returned at once. The placeholder of 10,000 would have put the note on 84% of passing checks. Changelogs are left out, because they were half of the files named, they are meant to grow, and agents search them rather than read them. With both, small and medium repositories see the note on about a fifth of passing checks.
- **Decided by**: overseer, 2026-12-24.
