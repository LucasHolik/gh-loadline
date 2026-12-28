---
id: B-016
title: A test of hostile logs can go over its time on macOS
status: fixed
date: 2026-12-28
paths:
  - tests/import.rs
---

- **Steps**: `hostile_logs_are_read_quickly` has 60 seconds for 16 logs. On 2026-12-28 it went over them on `macos-26-intel` and stopped the release of 0.4.1. CI passed it on the same commit. All tests of `tests/import.rs` together took between 27 and 62 seconds there in nine other runs, so the speed of these runners differs a lot. On Linux this test takes about 10.
- **Severity**: medium. Nothing is slow for users, but it can stop any release until somebody runs the failed jobs again.
- **Location**: one clock for all 16 logs in `tests/import.rs`, and in the two tests beside it. The reader is not at fault: the time grows in step with the length.
- **Fixed**: each log has a time of its own (D-056). There is no test of the test. Bad readers in a copy showed that it still finds them.
