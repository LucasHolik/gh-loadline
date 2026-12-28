---
id: D-056
title: Tests of hostile logs give each log a time of its own
status: accepted
date: 2026-12-28
paths:
  - tests/import.rs
---

- **Context**: `hostile_logs_are_read_quickly` read 16 logs in 60 seconds, and stopped a release on a slow macOS runner (B-016). Nothing is wrong with the reader: twice the length takes about twice as long. The tests use a build without optimisation, which is about 4 to 11 times slower than a release, and that runner was about 8 times slower than a cloud session. So 8 to 9 seconds here became 66 there.
- **Choice**: each log has a time of its own, in the three tests of hostile logs: 30 seconds for the 16 logs and for those with statuses, and 25 for those that deny one. A log that takes too long is named, with its time. The slowest log takes less than 2 seconds here, so about 15 on such a runner. The logs stay as they were.
- **What it finds**, tried with bad readers in a copy: one that reads the text again from its start for each link, line, ID, block or word of a status, one that reads each denial to the end of the text, and one that looks through a list of all statuses so far for each new one. For a single log this is stricter than before: in the first test, about 29 seconds more than now fail here, and before it took about 52.
- **What it does not find**: many small slowdowns that only together went over the time, which the benchmarks before a release may show. And, as before, a reader that starts again but searches with the quick functions of the standard library, or one that starts again for each denial, because the log of those is short.
- **Ruled out**: a longer time for all logs together, which would find less in each. Shorter logs: the normal time falls with the length, but what a bad reader adds falls with its square. With half of the 100,000 links, one bad reader took 15 seconds and passed, and with all of them 47. Optimised builds for tests, which take two to three times as long to build from nothing. Reading links and definitions in one pass, which saves users almost nothing.
- **Tests changed**: `hostile_logs_are_read_quickly`, `hostile_logs_with_statuses_are_read_quickly` and `hostile_logs_that_deny_statuses_are_read_quickly`, only in how they measure time.
- **Decided by**: overseer, 2026-12-28, after the user asked for a fix of B-016.
