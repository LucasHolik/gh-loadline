---
id: D-032
title: What `show` and `status` print
status: accepted
date: 2026-12-24
paths:
  - src/show.rs
  - src/status.rs
---

- **`show`**: problems come first, above the records, so that a long record cannot push them out of sight. An ID in another letter case is accepted if only one can be meant. Any other mistake, such as `D-12` for `D-012`, is answered with "Did you mean", because showing a record that was not asked for could mislead. No limit, because whoever names a record wants all of it.
- **`failed`** is the status in the JSON of `show` with exit code 1, as for `check`.
- **`status`** exits with 0 whatever it finds, because `check` is what fails. Its text stays on one screen, and `--json` has everything. It finds the records that `context .` does not find with the search of `context` itself, so that the two cannot disagree. A record with a pattern that is not valid is named as one that cannot be used, but still counted, because its status is known.
- **B-003**: a replacement that is known is named next to the one that is only possible, in the entry of the record. At most three of each are named, and other known ones counted, because a list for each record grew with the cube of their number: a hostile repository of 2 MB took 1 GB.
- **The JSON reference** moves from the README to `docs/json.md`, because it had become longer than the rest of what a newcomer reads.
- **Decided by**: overseer, 2026-12-24.
