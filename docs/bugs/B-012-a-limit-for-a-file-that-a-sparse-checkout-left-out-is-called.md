---
id: B-012
title: A limit for a file that a sparse checkout left out is called useless
status: fixed
date: 2026-12-26
paths:
  - src/config.rs
---

- **Steps**: `[limits]` has a line for `docs/plan.md`, and a sparse checkout left that file out. `loadline check` warned that the key matches no file, and said to correct or remove the line, which other machines need.
- **Severity**: low. It is only a warning, but `--strict` fails on it.
- **Location**: `Settings` in `src/config.rs`.
- **Fix**: files that a sparse checkout left out count as matched. Test: `a_key_for_what_a_sparse_checkout_left_out_is_no_warning`.
