---
id: B-017
title: A test of a long baseline has little room on macOS
status: open
date: 2026-12-28
paths:
  - tests/baseline.rs
---

- **Steps**: found while looking into B-016, by reading the time stamps in the logs of CI. A test in `tests/baseline.rs` with tens of thousands of entries has 60 seconds, takes about 3 here, and took about 35 on `macos-26-intel` in a run that passed. A runner that is 1.7 times slower than that one would fail it, and stop a release.
- **Severity**: low. It has not failed yet, and running the failed jobs again would get past it.
- **Location**: `tests/baseline.rs`. The time there is worked out from the order of the tests, so measure it first.
