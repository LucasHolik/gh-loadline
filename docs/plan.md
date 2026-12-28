# Plan

The roadmap in [rough_plan.md](rough_plan.md) is finished. Phase 4 ended with 0.4.0, and [completed_plan.md](completed_plan.md) has its summary, with an honest assessment of the success criteria.

0.4.1 is a patch release that the user asked for (B-015), and [completed_plan.md](completed_plan.md) has it too. The user merges its PR, which releases it.

If 0.4.1 is not on crates.io and the releases page, or `after-release.yml` was not green for it, finish that first. A failed Release run can be run again.

There is no next part. v1.0.0 waits until the user has used Loadline in another repository. Then plan a phase from what that showed, starting with the two criteria that are not shown: whether `context` finds what agents would have missed, and whether entry files stop growing.

Until then, only bugs, and changes that the user asks for. Do not invent more work. One bug is open, B-014, of low severity. E-197 is open too, and is the part below.

The explanation of records in the README, which the user asked for after 0.4.0, is done (D-053). crates.io shows it from 0.4.1.

## Part 1: imported records that pass Prettier (0.4.2)

The user asked for this on 2026-12-28, after 0.4.1, on the branch `claude/import-prettier`, which starts from the one of 0.4.1. The user merges the PR, which releases it.

- **Goal**: what D-055 says. If a log passes `prettier --check`, so does every record that `import` makes from it.
- **Changes**: `src/logs/moved.rs`, with a new child of `src/logs.rs` or of `moved` for the white space, `src/markdown.rs` for what has to be known about blocks and tables, and `is_text_of` in `src/logs.rs` for records that an older version wrote. No new dependency, no key in `loadline.toml`, no option.
- **Tests**, without Prettier or Node: each case and each exception in D-055, with LF and CRLF, a table with each alignment, in a list and in a quote, a table that was not aligned, a second import of records in the old and in the new form, and random texts in which nothing but white space changes and which read the same.
- **Acceptance criteria**: the tests, `scripts/verify.sh`, the benchmark of `import`, and a comparison by hand with Prettier 3.10.3 on many random logs that pass it.
- **Existing tests affected**: only those that expect the old white space in exactly these cases, each named in D-055.
- **Status**: in progress, attempt 1 of 3.
