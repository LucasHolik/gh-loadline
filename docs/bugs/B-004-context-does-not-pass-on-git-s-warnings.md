---
id: B-004
title: "`context` does not pass on Git's warnings"
status: fixed
---

- **Steps**: make `a/.gitignore` a symlink to `.gitignore`, so that Git warns while it lists files. `check`, `show` and `status` say so. `loadline context .` does not, although a record or a file may be missing because of it.
- **Severity**: low.
- **Location**: `src/context.rs`, `gaps`.
- **Status**: fixed in phase 2, part 6. Regression test: `what_git_warned_about_may_be_missing`.
