---
id: E-171
title: A Loadline that crashes in a hook
status: handled
paths:
  - src/hook.rs
---

The commit stops, in the hook of Loadline and with the lines for somebody's own script. Handled: `a_loadline_that_cannot_run_stops_the_commit_and_says_so`, `an_extension_that_cannot_run_stops_the_commit_too`, `the_printed_lines_tell_a_loadline_that_fails_from_none`. If an extension of gh cannot start, the hook says that the check failed, below gh's own message. With the lines for Lefthook, which ask `loadline --version`, the commit goes through. Not handled there, low priority.
