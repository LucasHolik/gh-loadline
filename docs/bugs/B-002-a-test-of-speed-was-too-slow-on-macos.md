---
id: B-002
title: A test of speed was too slow on macOS
status: fixed
---

- **Steps**: `files_that_load_many_others_with_errors_are_compared_quickly` went over its 20 seconds on `macos-26-intel`, because its files needed 180,000 path lookups. It would have stopped the release of 0.1.0.
- **Severity**: medium.
- **Location**: `tests/repeats.rs`.
- **Status**: fixed in phase 1, part 6, before merging, by giving the test files that share one import. Its bound is the same. Comparing files that import each other is also about six times faster for 1,000 of them. CI on macOS covers it.
