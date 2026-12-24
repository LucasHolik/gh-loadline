# Edge cases

Phase numbers say when each one is expected to be handled.

## Reading files

- **E-001. CRLF line endings and byte order marks.** The estimate matches the same file with LF endings and no mark (D-004). Not handled, phase 0.
- **E-002. Files that are not valid UTF-8, or are binary.** Never a crash. An entry file is still estimated, and other binary files are ignored. Not handled, phase 0 for entry files and phase 1 for the rest.
- **E-003. Very large files.** Memory use stays bounded. Not handled, phase 1.
- **E-004. A symlink that leads out of the repository.** Never followed. It is reported rather than silently skipped. Not handled, phase 0.
- **E-005. AGENTS.md and CLAUDE.md that are symlinks to each other.** Common in practice. Both are reported, and the target is inside the repository, so it is read. Not handled, phase 0.
- **E-006. Terminal control characters in file names or content.** Stripped or escaped before printing, so a repository cannot alter the terminal. Not handled, phase 0.
- **E-007. File names with spaces, quotes, newlines or non-English characters.** Shown correctly. Git output is read with `-z`, so Git's own quoting never appears. Not handled, phase 1.

## Repositories

- **E-010. Running from a subfolder.** The same result as from the top. Not handled, phase 0.
- **E-011. Running outside a repository, or without Git installed.** A clear error and exit code 2. Not handled, phase 0.
- **E-012. A repository with no commits.** Works on the files present. Not handled, phase 0.
- **E-013. A bare repository.** A clear error and exit code 2. Not handled, phase 0.
- **E-014. Worktrees, submodules and shallow clones.** `check` covers the worktree it runs in, and does not descend into submodules, which are separate repositories. Not handled, phase 1.
- **E-015. Files deleted from disk but still in the index.** Ignored. Not handled, phase 1.
- **E-016. Untracked files.** Included unless ignored by Git, because agents load them too. Not handled, phase 1.
- **E-017. No entry files at all.** Says so and exits 0. Not handled, phase 0.

## Imports

- **E-020. An import loop.** Each file is counted once, and the loop ends. Not handled, phase 1.
- **E-021. Imports nested deeper than agents follow.** Claude Code stops after four hops. Files beyond that are not counted, and the output says so. Not handled, phase 1.
- **E-022. `@` inside code spans, code blocks and HTML comments.** Not an import. Not handled, phase 1.
- **E-023. `@name` mentions, email addresses and package names such as `@scope/name`.** Not reported as broken imports. Not handled, phase 1.
- **E-024. Imports from the home folder or outside the repository.** Never read. Named in the output as not counted. Not handled, phase 1.
- **E-025. Escaped spaces in an import path, such as `@docs/My\ Notes.md`.** Followed. Not handled, phase 1.
