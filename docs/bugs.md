# Bugs

## Open

None.

## Fixed

### B-001. A config with very many keys was slow

- **Steps**: a `loadline.toml` with 100,000 limits took 30 seconds, because finding the line of each key read the file from the start.
- **Severity**: low.
- **Location**: `src/config.rs`.
- **Status**: fixed in phase 1, part 4. Regression test: `tens_of_thousands_of_findings_are_reported_quickly`.
