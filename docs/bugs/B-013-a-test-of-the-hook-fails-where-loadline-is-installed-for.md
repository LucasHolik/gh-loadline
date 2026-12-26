---
id: B-013
title: A test of the hook fails where Loadline is installed for everybody
status: fixed
date: 2026-12-26
paths:
  - tests/hook.rs
---

- **Steps**: put `loadline` in `/usr/local/bin` and run `cargo test --test hook`. `an_extension_that_cannot_run_stops_the_commit_too` fails, because the hook adds that folder to `PATH` and finds the real program before the broken extension of the test.
- **Also**: a round of `a_commit_goes_through_exactly_when_the_check_passes` ran the installed program without noticing, so it passed only if that one worked.
- **Severity**: low. The hook is right, and only the tests are wrong. Both looked for such a program only after the part that it affects.
- **Location**: `tests/hook.rs`.
- **Fix**: both look first. The first then skips all of itself, and the second the round with the extension. Tried with `loadline` mounted there.
