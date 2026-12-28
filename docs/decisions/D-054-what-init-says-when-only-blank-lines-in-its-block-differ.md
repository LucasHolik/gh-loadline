---
id: D-054
title: What init says when only blank lines in its block differ
status: accepted
date: 2026-12-27
paths:
  - src/block.rs
  - tests/init.rs
---

- **Context**: the block now has a blank line inside each mark, as Prettier wants (B-015). Everybody with the block of 0.4.0 gets the new one from their next `loadline init`, which would tell them that somebody may have edited it.
- **Choice**: if the old block and the new one have the same lines apart from blank ones, in the same order, `init` says that only blank lines in the block were changed. It blames nobody, and does not send people to `git diff`, because nothing of theirs is gone.
- **Everything else** keeps the message that it had, also a line that was deleted, moved or doubled. No line is gone then either, so an empty list of lost lines does not show that only blank lines differ.
- **Still written**: `init` brings such a block to its own form, so that every repository with the same version has the same block.
- **Ruled out**: treating blank lines as no difference and writing nothing. Repositories with the old block would keep failing Prettier's check, and `init` would call them set up.
- **Tests changed**: `a_block_without_both_marks_stops_everything` in `tests/init.rs` names lines of the block by number, and those below the first new blank line move.
- **Decided by**: overseer, 2026-12-27, after a request of the user.
