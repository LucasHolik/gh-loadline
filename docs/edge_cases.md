# Edge cases

Phase numbers say when each one is expected to be handled.

## Reading files

- **E-001. CRLF line endings and byte order marks.** The estimate matches the same file with LF endings and no mark (D-004). Handled: `line_endings_and_a_byte_order_mark_do_not_change_the_estimate`.
- **E-002. Files that are not valid UTF-8, or are binary.** Never a crash. An entry file is still estimated, and other binary files are ignored. Entry files handled: `a_binary_entry_file_is_still_estimated`. The rest not handled, phase 1.
- **E-003. Very large files.** Memory use stays bounded. Not handled, phase 1.
- **E-004. A symlink that leads out of the repository.** Never followed. It is reported rather than silently skipped. A link to a folder inside the repository is ignored, like a real folder. Handled: `a_link_out_of_the_repository_is_not_followed`, `checks_symlinks_in_every_part_of_a_path`.
- **E-005. AGENTS.md and CLAUDE.md that are symlinks to each other.** Common in practice. Both are reported, and the target is inside the repository, so it is read. Handled: `a_link_to_the_other_entry_file_is_read`.
- **E-006. Terminal control characters in file names or content.** Stripped or escaped before printing, so a repository cannot alter the terminal. Handled: `messages_from_git_are_kept_but_made_safe_to_print`, `printable_escapes_control_characters`. New output must go through `text::printable`.
- **E-007. File names with spaces, quotes, newlines or non-English characters.** Shown correctly. Git output is read with `-z`, so Git's own quoting never appears. Not handled, phase 1.
- **E-008. Symlinks on Windows without symlink support.** Git checks them out as small text files holding the target path, so the estimate is far too low. The index still records them as links (mode 120000). Not handled, phase 1.
- **E-009. UTF-16 files.** Overestimated, at about double for English text. Agents are unlikely to read them properly either. Not handled, no plan to.

## Repositories

- **E-010. Running from a subfolder.** The same result as from the top. Handled: `a_subfolder_gives_the_same_result`.
- **E-011. Running outside a repository, or without Git installed.** A clear error and exit code 2. Handled: `outside_a_repository_is_an_error`, `a_missing_git_is_an_error`.
- **E-012. A repository with no commits.** Works on the files present. Handled: every test repository without commits, such as `reports_both_entry_files_on_one_line`.
- **E-013. A bare repository.** A clear error and exit code 2. Handled: `a_repository_without_a_working_tree_is_an_error`.
- **E-014. Worktrees, submodules and shallow clones.** `check` covers the worktree it runs in, and does not descend into submodules, which are separate repositories. Handled for entry files at the top: `a_linked_worktree_is_checked_instead_of_the_main_one`, `a_submodule_is_checked_separately_from_its_parent`. Shallow clones, and nested files in submodules, not handled, phase 1.
- **E-015. Files deleted from disk but still in the index.** Ignored. Not handled, phase 1.
- **E-016. Untracked files.** Included unless ignored by Git, because agents load them too. Not handled, phase 1.
- **E-017. No entry files at all.** Says so and exits 0. Handled: `no_entry_files_is_fine`.
- **E-018. Git running a program named in the repository's own config.** `core.fsmonitor` can name a program that `git ls-files` runs. Loadline must never run code from the repository, so it has to be switched off for every Git command. Not handled, phase 1.
- **E-019. Running inside a Git hook, where GIT_DIR is set.** The same result as outside one (D-012). Handled: `git_dir_from_a_hook_does_not_change_the_result`. The files on disk are measured, not the staged content. Phase 3 decides whether the hook needs more.
- **E-030. Git changing the wording of its errors.** Only `not a git repository (or any` is relied on, checked with Git 2.43, 2.55 and 2.56. If it changes, users still see Git's own message and exit code 2. Handled: `outside_a_repository_is_an_error`.

## Imports

- **E-020. An import loop.** Each file is counted once, and the loop ends. Not handled, phase 1.
- **E-021. Imports nested deeper than agents follow.** Claude Code stops after four hops. Files beyond that are not counted, and the output says so. Not handled, phase 1.
- **E-022. `@` inside code spans, code blocks and HTML comments.** Not an import. Not handled, phase 1.
- **E-023. `@name` mentions, email addresses and package names such as `@scope/name`.** Not reported as broken imports. Not handled, phase 1.
- **E-024. Imports from the home folder or outside the repository.** Never read. Named in the output as not counted. Not handled, phase 1.
- **E-025. Escaped spaces in an import path, such as `@docs/My\ Notes.md`.** Followed. Not handled, phase 1.
