---
id: B-003
title: "`context` calls a replacement unknown although one is known"
status: fixed
---

- **Steps**: D-002 supersedes D-001. D-003 mentions D-001 in a `supersedes` that cannot be read. A file cites D-001. D-002 is printed, and then a line says "Superseded by a record that is not known: D-001", with D-003 as a possible one. "Perhaps also superseded by" would be true.
- **Severity**: low.
- **Location**: `src/context/report.rs`.
- **Status**: fixed in phase 2, part 4. Regression test: `is_only_perhaps_so_if_a_replacement_is_known`.
