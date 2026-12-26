---
id: B-006
title: "`import` takes a part of Loadline's block into a record"
status: fixed
---

- **Steps**: an AGENTS.md whose last section is a log. `loadline init` adds its block below it. `loadline import AGENTS.md --write` then ends the last record with the mark that starts the block, or with the whole block if the entries have `#` headings. Whoever removes the entry from AGENTS.md as `import` shows it removes the mark too, and the next `init` refuses the file and says how to repair it.
- **Severity**: medium. Nothing is lost, but the record has text that is no part of the entry.
- **Location**: `src/logs/split.rs`, which does not know the marks.
- **Status**: fixed in phase 3, part 6a. The block is a piece of its own that ends the entries above it. Regression tests: `the_block_of_loadline_is_in_no_record`, `the_block_of_loadline_is_a_piece_of_its_own`.
