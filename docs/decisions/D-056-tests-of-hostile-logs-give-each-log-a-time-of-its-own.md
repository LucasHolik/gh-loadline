---
id: D-056
title: Tests of hostile logs give each log a time of its own
status: accepted
date: 2026-12-28
paths:
  - tests/import.rs
---

- **Context**: `hostile_logs_are_read_quickly` read 16 logs in 60 seconds, and stopped a release on a slow macOS runner (B-016). Nothing is wrong with the reader: the time of every log grows in step with its length. The tests use a build without optimisation, which is about 7 times slower than a release, and that runner is about 7 times slower again. So 9 seconds here became 66 there.
- **Choice**: each log has a time of its own, in the three tests of hostile logs: 30 seconds for the 16 logs, 50 for those with statuses and 25 for those that deny one. A log that takes too long is named, with its time. The log with 100,000 links, by far the slowest, has 50,000 now.
- **What it still finds**: a reader that starts again from the top for each part of one log. For a single log this is stricter than before, because about 29 seconds more than now make the first test fail here, and before it took about 52.
- **What it no longer finds**: many small slowdowns that only together went over the time. The benchmarks before a release show those.
- **Ruled out**: a longer time for all logs together, which would find less in each. Shorter logs, because the normal time falls with the length, but what a bad reader adds falls with its square, so the two are harder to tell apart. Optimised builds for tests, which take two to three times as long to build from nothing. Reading links and definitions in one pass, which saves users almost nothing.
- **Tests changed**: `hostile_logs_are_read_quickly`, `hostile_logs_with_statuses_are_read_quickly` and `hostile_logs_that_deny_statuses_are_read_quickly`, as above.
- **Decided by**: overseer, 2026-12-28, after the user asked for a fix of B-016.
