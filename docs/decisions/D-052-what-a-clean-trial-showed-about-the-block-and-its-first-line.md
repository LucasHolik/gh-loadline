---
id: D-052
title: What a clean trial showed about the block, and its first line
status: accepted
date: 2026-12-26
paths:
  - src/block.rs
---

- **Context**: the trial in part 4a was not clean, because the agent had read about it. A clean one ran on 2026-12-26: a small shop in Python, in a repository of its own, where only the block and what `init` writes mentioned Loadline. Three tasks, each with one record: a rule for rounding discounts, no email addresses in an export, and a provider that charges twice if asked again. The code hinted at the last two, with an unused `pseudonym` and with `find` in a docstring. Each run was a fresh agent, of one product and one model, that knew nothing of the trial. A script checked what the code then did.

| Repository | Runs | Ran `context` | Read it before the first edit | Did what the record says |
| --- | --- | --- | --- | --- |
| 5 records, the block | 9 | 9 | 0 | 9 |
| 5 records, no Loadline, one line that names `docs/` | 9 | - | - | 9 |
| 162 records, the block | 9 | 9 | 2 | 9 |
| 162 records, no Loadline, one line that names `docs/` | 9 | - | - | 9 |
| 162 entries in three long logs, one line that names them | 9 | - | - | 9 |
| 162 records, the block with "and read it" | 9 | 9 | 4 | 9 |
| 162 records, the block as it is now | 9 | 8 | 3 | 9 |

An edit counts from the first attempt, even if the permissions of the trial refused it, as they did in 22 of the 36 runs with the block. Many agents then ran `context` alone first, so by the first edit that took effect the four numbers are 1, 5, 7 and 7.

- **What it shows**: agents run `context` without being reminded. All 36 that had the block tried to, and 35 got its output. The permissions of the trial refused the other one, which then did without. It found no record that they would have missed: all 63 agents found theirs in a search of their own, before any edit. They mostly ran `context` in the same step as their first edit, or after it.
- **What it does not show**: whether that holds for a large repository, for other agents, or for a record that no search for words of the task finds. In all of these a word of the task or of the file name, such as `export` or `charge`, was in the record. All repositories had the records in some form, so it does not show what they are worth either.
- **Choice**: the first line of the block says to read the records before writing a change. With both wordings that say "read", 7 of 18 agents did so, against 2 of 9 in the same repository before. That may be chance. It is still what was meant all along, it costs one character, and 0.4.0 changes the block anyway.
- **Ruled out**: a hook that supplies `context` when an agent opens a file. It stays on the list for later, because the trial shows no harm that it would prevent.
- **Decided by**: overseer, 2026-12-26.
