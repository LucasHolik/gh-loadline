# Plan

The roadmap in [rough_plan.md](rough_plan.md) is finished. Phase 4 ended with 0.4.0, and [completed_plan.md](completed_plan.md) has its summary, with an honest assessment of the success criteria.

0.4.1 (B-015) and 0.4.2 (D-055) are patch releases that the user asked for, and [completed_plan.md](completed_plan.md) has them too. The user merges the PR of 0.4.2, which releases it.

If 0.4.2 is not on crates.io and the releases page, or `after-release.yml` was not green for it, finish that first. A failed Release run can be run again.

There is no next part. v1.0.0 waits until the user has used Loadline in another repository. Then plan a phase from what that showed, starting with the two criteria that are not shown: whether `context` finds what agents would have missed, and whether entry files stop growing.

Until then, only bugs, and changes that the user asks for. Do not invent more work. Two bugs are open, B-014 and B-017, both of low severity, and B-016 is the part below.

The explanation of records in the README, which the user asked for after 0.4.0, is done (D-053). crates.io shows it from 0.4.1.

## Part 1: a test of hostile logs that fits its time (B-016)

The user asked for this on 2026-12-28. It changes no version, so merging it releases nothing. The branch starts from the one of 0.4.2.

- **Goal**: `hostile_logs_are_read_quickly` no longer fails on a slow runner, and still fails if reading a hostile log becomes slow.
- **Diagnosis**: no fault in the reader. The test gives one clock to 16 reads by a build without optimisation, and the runner is about 7 times slower than a cloud session.
- **Changes**: only `tests/import.rs`, as D-056 says: a time for each log, in one helper, for the three tests of hostile logs, and half as many links in one log. No code of Loadline changes.
- **Tests**: that a reader which starts again for each link, each line or each ID makes them fail, by mutation in a copy.
- **Acceptance criteria**: much more room below the bound than before, shown by measuring, and green CI on macOS.
- **Existing tests affected**: the three in D-056.
- **Status**: in progress, attempt 1 of 3.
