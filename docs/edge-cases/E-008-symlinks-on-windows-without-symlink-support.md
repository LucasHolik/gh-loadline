---
id: E-008
title: Symlinks on Windows without symlink support
status: handled
paths:
  - src/repo.rs
---

Git checks them out as small text files holding the target path, so the estimate is far too low. The index still records them as links (mode 120000). The link is followed under the usual rules, and Git's own copy settles whether a file that leads nowhere is a broken link or replaced text. Handled: the tests in `links_checked_out_as_files`.
