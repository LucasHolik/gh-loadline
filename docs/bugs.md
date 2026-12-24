# Bugs

## Open

None.

## Fixed

### B-002. A test of speed was too slow on macOS

- **Steps**: `files_that_load_many_others_with_errors_are_compared_quickly` went over its 20 seconds on `macos-26-intel`, because its files needed 180,000 path lookups. It would have stopped the release of 0.1.0.
- **Severity**: medium.
- **Location**: `tests/repeats.rs`.
- **Status**: fixed in phase 1, part 6, before merging, by giving the test files that share one import. Its bound is the same. Comparing files that import each other is also about six times faster for 1,000 of them. CI on macOS covers it.

### B-001. A config with very many keys was slow

- **Steps**: a `loadline.toml` with 100,000 limits took 30 seconds, because finding the line of each key read the file from the start.
- **Severity**: low.
- **Location**: `src/config.rs`.
- **Status**: fixed in phase 1, part 4. Regression test: `tens_of_thousands_of_findings_are_reported_quickly`.
