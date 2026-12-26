---
id: D-031
title: How changed files are found
status: accepted
date: 2026-12-24
paths:
  - src/repo/changed.rs
---

- **Filters**: switched off with `--config-env=filter.<name>.<key>=<empty variable>` for each one that `git config` lists. The plan said `GIT_CONFIG_COUNT`, but `GIT_CONFIG_PARAMETERS`, which Git sets for `git -c`, beats it, and then a filter ran. This beats both. Only `git diff-files` compares contents. The other commands read objects, refs or the index. Tried with about 50 hostile repositories on Git 2.43 and 2.56.
- **The default branch**: the `HEAD` of `origin` or `upstream`, or else `main`, `master` or `trunk` there, then the first other remote, then local branches. If both remotes have one, the nearest shared commit counts. The local one comes last, because commits that are not pushed yet are changes too.
- **Never silently less**: if something cannot be compared, a sentence says what. Without a shared commit, as in a shallow clone, it compares with the tip of the default branch, which lists too much rather than too little.
- **Forks**: if the nearest shared commit is not in the other remote's branch, a sentence says so, unless only `origin` lags behind `upstream`, where nothing is missed.
- **Submodules and nested repositories** on disk are named in one sentence, because nothing in them is compared.
- **`GIT_ADVICE=0`** for every Git command, because hints in several lines looked like warnings.
- **Decided by**: overseer, 2026-12-24.
