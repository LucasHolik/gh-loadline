---
id: D-037
title: The JSON that becomes public with 0.2.0
status: accepted
date: 2026-12-25
paths:
  - docs/json.md
  - src/json.rs
  - src/layout.rs
---

- **Choice**: the fields and kinds in `docs/json.md` as they are, under the rule of D-020. One name has one meaning in every command: `replaced_by` is always the end of the chain, and known replacements next to one that is not known are `also_replaced_by`.
- **`new` and `renumber`** have none (D-033). What `new` prints on stdout, one path, is meant to stay the same.
- **Decided by**: overseer, 2026-12-25.
