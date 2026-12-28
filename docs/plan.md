# Plan

The roadmap in [rough_plan.md](rough_plan.md) is finished. Phase 4 ended with 0.4.0, and [completed_plan.md](completed_plan.md) has its summary, with an honest assessment of the success criteria.

0.4.1 (B-015) and 0.4.2 (D-055) are patch releases that the user asked for, and [completed_plan.md](completed_plan.md) has them too. The user merges the PR of 0.4.2, which releases it.

If 0.4.2 is not on crates.io and the releases page, or `after-release.yml` was not green for it, finish that first. A failed Release run can be run again.

There is no next part. v1.0.0 waits until the user has used Loadline in another repository. Then plan a phase from what that showed, starting with the two criteria that are not shown: whether `context` finds what agents would have missed, and whether entry files stop growing.

Until then, only bugs, and changes that the user asks for. Do not invent more work. Two bugs are open, B-014 and B-017, both of low severity. B-016, a test that stopped a release on a slow runner, is fixed (D-056).

The explanation of records in the README, which the user asked for after 0.4.0, is done (D-053). crates.io shows it from 0.4.1.
