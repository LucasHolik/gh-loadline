# Plan

The roadmap in [rough_plan.md](rough_plan.md) is finished. Phase 4 ended with 0.4.0, and [completed_plan.md](completed_plan.md) has its summary, with an honest assessment of the success criteria.

If 0.4.0 is not on crates.io and the releases page, or `after-release.yml` was not green for it, finish that first. A failed Release run can be run again.

There is no next part. v1.0.0 waits until the user has used Loadline in another repository. Then plan a phase from what that showed, starting with the two criteria that are not shown: whether `context` finds what agents would have missed, and whether entry files stop growing.

Until then, only bugs, and changes that the user asks for. Do not invent more work. One bug is open, B-014, of low severity. The part below fixes B-015. E-197 is open too, and waits for the user to decide.

The explanation of records in the README, which the user asked for after 0.4.0, is done (D-053). crates.io shows it only after the next release.

## Part 1: a block that Prettier leaves alone (0.4.1)

The user asked for this on 2026-12-27, as a patch release. The user merges the PR, which releases it.

- **Goal**: `prettier --check` passes on the block that `loadline init` writes, so that the two no longer undo each other (B-015).
- **Changes**: in `src/block.rs`, one blank line in `TEXT` after the start mark and one before the end mark, and what `init` says when only blank lines differ (D-054). `src/init.rs` only if the interface between them has to change for that. Nothing else that Loadline writes changes.
- **Tests**, without Prettier or Node:
  - the block has exactly one blank line inside each mark, which fails before the fix
  - the block of 0.4.0, written out in the test, becomes the new one, with LF and with CRLF, the text around it stays, and a second run writes nothing
  - the message when only blank lines differ, and the old message when a line was deleted or moved
- **Acceptance criteria**: the tests above, `scripts/verify.sh`, and Prettier 3.10.3 run by hand on the result.
- **Existing tests affected**: `a_block_without_both_marks_stops_everything` has line numbers of the block, which move (D-054). No other.
- **Status**: in progress, attempt 1 of 3 is built. Next: the review, then the PR, which the user merges.
