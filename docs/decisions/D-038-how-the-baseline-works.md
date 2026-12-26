---
id: D-038
title: How the baseline works
status: accepted
date: 2026-12-25
paths:
  - src/baseline.rs
  - src/config/baseline.rs
  - src/measure.rs
---

- **Growth**: a file fails only if it is larger than its entry. Up to 250 tokens of the frontmatter of a record do not count towards that, because the first useful thing to do with a long record that was imported is to add `paths`, and superseding one changes its status. Neither should fail the check. That is room for both, but not without end: frontmatter has no limit of its own, and text between two horizontal rules looks like it, so all of it would let a file grow unseen. The price is that the text of a record may grow by what its frontmatter was, up to 250 tokens, once. The alternatives were some slack in each number, which entry files and records without frontmatter would get too, and letting commands raise an entry, which would end the promise that none does. Entry files have no such allowance, because agents load all of them.
- **One file, edited in place**: `loadline baseline` changes only numbers and lines that go, so comments, order and line endings stay. It clamps every number and reads the text back before it writes. An entry whose size is not known now, for example because an import cannot be read, a sparse checkout left it out or it is in a submodule and not here, stays as it is.
- **Kinds**: a file that has outgrown its entry is `file-over-baseline`, a new kind, because `file-over-limit` already has a meaning (D-020). Entries that are not needed, or whose file is gone, are warnings, because somebody can fix them.
- **An entry no greater than the limit** has no effect, so the file gets the usual error.
- **A mistake in the file** stops every command with exit code 2, as one in `loadline.toml` does. Ignoring it would report files as too long that are not to blame.
- **Other checks leave the file alone**: IDs in its paths are not citations, or every long record would count as cited, and only a key with its exact name in `[limits]` gives it a limit.
- **Decided by**: overseer, 2026-12-25.
