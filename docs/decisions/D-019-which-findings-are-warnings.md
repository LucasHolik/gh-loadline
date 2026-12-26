---
id: D-019
title: Which findings are warnings
status: accepted
date: 2026-12-24
paths:
  - src/findings.rs
---

- **Context**: the specification has warnings, which fail only with `--strict`, but the first ones it lists arrive in phase 2. Until then `--strict` would do nothing.
- **Options**: leave `--strict` to phase 2, ship it doing nothing, or make some of the present notes warnings.
- **Choice**: a warning is probably a mistake that somebody can fix in the repository, such as an import of a missing file, or a limit that applies to nothing. A note is only information, such as an import from the home folder. CI can then use `--strict` to catch a mistyped path, and the word tells an agent whether there is something to do.
- **Tests changed**: those that expected `note:` for a finding that is now a warning change only that word, and the helper `assert_notes` leaves it to its callers. `links_that_lead_nowhere_or_outside_are_named` expects warnings before notes. `four_imports_in_a_row_are_followed_and_a_fifth_is_not` expects one more sentence, which offers backticks as a way out. Three tests and the helper have new names, because they said "note". `a_config_without_limits_keeps_the_defaults` uses a smaller README.md, still over the default limit, so that the new note about large files does not appear.
- **Decided by**: overseer, 2026-12-24.
