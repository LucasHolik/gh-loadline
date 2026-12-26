---
id: B-005
title: "`new` says that there is nothing to do about a mention that `check` already fails on"
status: fixed
---

- **Steps**: D-001 cites `D-050`, which no record has, so `check` fails. `loadline new decision x` gives out `D-051` and says that the mention of `D-050` is probably an entry of a log, and that there is nothing to do.
- **Severity**: low.
- **Location**: `src/new.rs`, which only looks at new findings.
- **Status**: fixed in phase 2, part 6. `renumber` said the same, and an error beyond the ten that the text shows was missed too. Regression test: `a_mention_that_check_found_before_is_explained_truly`.
