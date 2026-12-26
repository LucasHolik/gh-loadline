---
id: D-044
title: The hook of `init --hook`
status: accepted
date: 2026-12-26
paths:
  - src/hook.rs
  - src/hook/managers.rs
  - src/repo/hook.rs
---

- **Exception to D-033**: `Repo::create_pre_commit_hook` is the only code that writes into Git's folder. It takes a text and nothing else, and creates the file `pre-commit`, which must not exist, in the hooks folder of this repository. `Repo::write` still refuses. Nothing is written if `core.hooksPath` is set or the folder is a symlink, because it is then somebody else's, or shared by many repositories. The hook is created only if the folder is `hooks` in this repository's Git folder, whatever any command of Git says.
- **Never next to a hook manager**: Husky 9 ignores a hook in `.git/hooks`, Lefthook renames it and does not run it, and simple-git-hooks overwrites or deletes it. So the files of nine managers are looked for, whether or not they are installed in this clone. For Husky, Lefthook, simple-git-hooks and pre-commit, with prek, the output has the lines to add, which were tried with the managers. For a config of Husky 4 it adds what that version needs. For the others it only names the file, because lines for each would cost more to keep right than they save. The output says that the check runs already only if a script that serves nothing but this hook has it, in the folder that Git uses. A mention in a file such as `package.json` may be for something else.
- **The files on disk are checked, not what is staged** (closes E-019). Reading the index would be a second way to measure everything, for the rare commit of half a file. The hook says so when it stops a commit. Some managers put unstaged changes away first, and then it is what is committed that is checked.
- **Without Loadline** the commit goes through with a notice. `gh extension list` tells whether the extension is there. The exit code of `gh loadline --version` does not: it is 1 without the extension, and also for one that cannot start. It gets a token that means nothing, `GH_TOKEN=none`, because gh refuses to list extensions for whoever is not signed in (tried with 2.4, 2.23, 2.45 and 2.89).
- **No `cd`** in the script, so that `git --work-tree` works (E-035). It sets `GIT_WORK_TREE` only where there is no `.git` at the top, as with `git --git-dir`.
- **A Loadline that crashes or cannot start** stops the commit, and the hook says that Loadline itself failed. A person can commit with `--no-verify`, but nothing goes unchecked in silence.
- **If the hook cannot be created**, the rest of the setup stays, and the exit code is 2.
- **Decided by**: overseer, 2026-12-26.
