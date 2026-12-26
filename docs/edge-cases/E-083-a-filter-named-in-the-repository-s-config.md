---
id: E-083
title: A filter named in the repository's config
status: handled
paths:
  - src/repo/changed.rs
---

Git runs it whenever it compares the content of a file on disk. `git diff`, `git status` and `git ls-files -m` do. So do `git diff-index` and `git diff-files`, if a file is as new as the index, when looking for renames, and inside submodules (tried with Git 2.43). `git ls-files` with `--stage` or `--others`, the listings that `check` uses, does not. For `--changed`, every filter is switched off (D-031). Handled: the tests in `programs_named_in_the_config` in `tests/changed.rs`.
