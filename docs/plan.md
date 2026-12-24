# Plan: phase 1, check

Goal of the phase: `loadline check` is useful in any repository with no setup, reads limits from `loadline.toml`, and ships as v0.1.0 for every platform.

Every part keeps the output rules in the specification: a passing check prints one short line, each problem names the file, the problem and the next step, and nothing is left out silently.

## Part 1: find every agent entry file

**Status**: done

**Goal**: `check` measures every agent entry file in the repository, not only the two at the top.

**Changes**

- `src/repo.rs`: `Repo::files()` lists the repository's files as sorted, forward-slash paths from the top. It runs `git ls-files -z` for tracked files and untracked files that are not ignored, removes duplicates (a merge conflict lists a file more than once), and leaves out submodules and files deleted from disk. A broken symlink is not a deleted file, and must still be reported.
- Every Git command runs with `-c core.fsmonitor=false`, so that it cannot run a program named in the repository's config (E-018). Put this where no later command can forget it.
- `src/check.rs`: entry files are any file named exactly `AGENTS.md`, `CLAUDE.md` or `GEMINI.md` in any folder, and `.github/copilot-instructions.md` at the top. Each is held to 4,000 tokens by itself.
- With many entry files the passing line stays short: it lists up to three, largest first, then `and N more`.

**Tests**: E-007, E-008, E-014 to E-016, E-018, nested files, a conflicted index, similar names that are not entry files (`agents.md`, `MY-AGENTS.md`), and an ignored entry file.

**Acceptance criteria**: tests pass on all platforms, and running from any subfolder gives the same output as from the top.

**Existing tests affected**: none expected, beyond any that assert nested files are not checked.

## Part 2: follow imports

**Status**: done

**Goal**: an entry file's size includes everything it imports with `@path`, because agents load that too.

**Changes**

- New module `src/imports.rs`, with one entry point: given a repository and an entry file, return the total tokens, the files counted, and what was not counted and why.
- The rules follow Claude Code's documentation (code.claude.com/docs/en/memory, read 2026-12-24): paths are relative to the importing file; an unescaped space ends the path and `\ ` escapes one; imports in code spans, code blocks and HTML comments do not count; imports nest up to four hops. Gemini CLI is close enough (its default is five levels) that one rule serves both.
- A file is counted once per entry file, which also ends loops.
- Trailing punctuation: try the path as written, then without trailing `.,;:!?)`.
- Not counted, but named in the output: imports from the home folder or outside the repository, files beyond four hops, and a missing target that ends in `.md`. Other text after `@` that matches no file is a mention, and is ignored. A missing import is a note, not a failure, in this phase.
- `src/check.rs`: the limit applies to the total. When a file is over, the message lists the largest contributors, so that the reader knows what to cut.
- New dependency: `pulldown-cmark` without default features, to find code and HTML regions. Scan the source text outside those regions, because the parser splits text at underscores. Phase 2 needs it for links.

**Tests**: E-020 to E-025, a chain of four and of five hops, one file imported twice, an import of a folder, a binary target, and `CLAUDE.md` containing only `@AGENTS.md`.

**Acceptance criteria**: tests pass, and in this repository CLAUDE.md is reported at the size of AGENTS.md plus its own line.

**Existing tests affected**: phase 0 tests whose fixture has a resolvable `@` import, if any.

## Part 3: limits from `loadline.toml`

**Status**: done

**Goal**: a repository can set its own limits for any file.

**Changes**

- New module `src/config.rs`: `Config::load(&Repo)` reads `loadline.toml` from the top, or gives the defaults. `Config::limit_for(path)` returns the limit that applies, if any. The defaults are entries of the same kind as the user's, so there is one rule for both.
- Format: `version = 1` (required) and a `[limits]` table from glob to whole number of tokens above zero. `*` does not cross a folder, `**` does, and there are no other wildcards (D-017). Keys match from the top of the repository, so `"AGENTS.md"` means the top one only.
- The most specific key wins: an exact path, then a glob whose last part names the file without a wildcard (`**/AGENTS.md`), then any other glob. Between two of the same kind, the one with more literal characters wins, then a user's key beats a default, then the smaller limit wins.
- A file matched by a limit is checked even if it is not Markdown. Entry files include their imports, and other files do not.
- Errors in the config exit with 2, because the check could not run. They name the file, the line, the problem and the next step: invalid TOML, an unknown key (with the nearest valid one), a missing or newer `version`, a bad glob, a key with backslashes, a limit that is not a positive whole number.
- A key that matches no file is a note, because it is often a typing mistake. This includes globs.
- `Config` is loaded once in `main` and passed to `check`. `Report` no longer holds a single limit, so each problem names the limit that applies to it, and the passing line stays short.
- This repository gets a `loadline.toml` with the limits in AGENTS.md section 5, and CI runs `cargo run -- check`.
- New dependencies: `toml`, only its parser, and `globset` (D-018).

**Tests**: each error above, precedence, ties, defaults with and without a config, non-ASCII paths, and running from a subfolder.

**Acceptance criteria**: tests pass, and CI fails if AGENTS.md or ARCHITECTURE.md outgrows its limit.

**Existing tests affected**: none.

## Part 4: findings, `--strict` and `--json`

**Status**: in progress

**Goal**: the report has its final shape for v0.1.0.

**Changes**

- One internal list of findings, each with a severity, a kind, a path, sometimes a line, a message and a next step. Text and JSON are two renderings of it, so that phase 2 only adds findings.
- Severities (D-019). An error fails. A warning is probably a mistake that somebody can fix, and fails with `--strict`: an import that is missing, broken, unreadable, not a file, written with backslashes or too deep, a key in `loadline.toml` that limits nothing, and a config that Git ignores. A note is only information, and never fails: imports of binary files, or from the home folder or outside the repository, large files, and warnings from Git.
- `--json`: one stable, documented object on stdout, always, including for a passing check and for one that could not run (D-020). Exit codes do not change.
- Text shows at most 10 findings of one kind, then says how many were left out and that `--json` shows them all (E-039).
- Pass on what Git prints on stderr when it succeeds, such as a warning about a folder it could not read (E-031), as a note that does not depend on Git's words.
- A note for other very large Markdown files, as one line of text that names the largest three. A placeholder of 10,000 tokens until part 6 chooses it. Decide from the size on disk where possible, so that small files are not read.
- Files over 10 MiB are never read into memory (E-003). A text file that has a limit, or an import, that is too large to read is an error. A binary one follows the rules for other binary files.

**Tests**: JSON parsed and checked for pass, fail, warning, note and config error; `--strict`; E-002, E-003, E-031 and E-039. Two small gaps from the part 3 review: an unknown key 3 or 4 edits away from a valid one gets no suggestion, and a file whose first zero byte comes just after the sample of `tokens::is_binary`.

**Acceptance criteria**: tests pass, and the JSON format is described in the README.

**Existing tests affected** (D-019), and no others:

- those that expect `note:` for a finding that is now a warning change only that word. The helper `assert_notes` no longer adds it, so its callers write it. It is now `assert_findings`, and three tests have `warning` in their names instead of `note`.
- `four_imports_in_a_row_are_followed_and_a_fifth_is_not` expects one more sentence of advice.
- `links_that_lead_nowhere_or_outside_are_named` expects the note after the warnings.
- `a_config_without_limits_keeps_the_defaults` has a smaller README.md, still over the default limit, that does not get the new note about large files.

## Part 5: the full release workflow

**Status**: todo

**Goal**: merging a version change builds binaries for six platforms, tags, creates the GitHub release and publishes the crate in one run.

**Changes**

- Extend `.github/workflows/release.yml`. Build on standard runners: Linux amd64 and arm64 as static musl binaries, macOS arm64 and amd64, Windows amd64 and arm64.
- Asset names end in gh's `OS-ARCHITECTURE` suffix, such as `gh-loadline-linux-amd64` and `gh-loadline-windows-amd64.exe`. gh picks the first asset whose name ends with the suffix, so checksums go in one `SHA256SUMS` file.
- Order: test, build and smoke test each binary, publish the crate, then tag and create the release. Each step first checks whether it is already done, so that a re-run finishes a partial release.
- Only the last job gets `contents: write`.
- The repository is now `gh-loadline` (D-013), and `Cargo.toml` and the README link to it. Test `gh extension install` once v0.1.0 is out, and only then put it in the README as the main route.
- Add the metadata that `cargo binstall` needs to find the assets, checked against its current documentation. It costs a few lines and gives Rust users the binaries too.
- macOS arm64 is the Mac build that matters most, and an Intel runner can build it but not run it. Add a job on `macos-latest` that runs the tests and smoke tests that binary. GitHub is short of those runners (D-009), so it does not block a merge or a release, but the run says clearly when it did not happen, and so does the session report. Make it the required Mac job, in place of Intel, once its queue is reliable.

**Tests**: a dry run of the build jobs on a PR branch, without credentials. actionlint.

**Acceptance criteria**: the build jobs are green for six platforms, and re-running a finished release changes nothing.

**Existing tests affected**: none.

## Part 6: measure, tune and release v0.1.0

**Status**: in progress

**Goal**: the defaults are right for real repositories, and v0.1.0 is out.

**Evidence**: `check` was run on 248 public repositories with agent files on 2026-12-24 (D-024). It takes 46 ms on 5,000 files and 0.4 s on 50,000.

**Changes**

- Report one text once (D-025). An entry file that is over its limit only because it is, or loads, another entry file that is itself over gets no error of its own. The error of the other file names it. This was a third of all errors in the sample.
- An import that is missing but that Git ignores is a note that it may exist on other machines, not a warning (D-025). All four missing imports in the sample were personal files such as `@CLAUDE.local.md`.
- An import that leads out of the repository also says to correct the path if it should be inside.
- The note about large files starts at 25,000 tokens and leaves out changelogs (D-024).
- Sort the file list once instead of keeping it sorted, and count characters faster. Keep the benchmark on 5,000 files as an ignored test with a generous bound, and measure the static Linux binary, which has a different allocator.
- README for v0.1.0. Set the version to 0.1.0.

**Tests**: symlinked, stub and copied entry files with equal and different limits; ignored and missing imports; changelog names. After the release: `cargo install loadline`, each asset that can be run here, and `gh extension install` through `after-release.yml`.

**Acceptance criteria**: v0.1.0 is on crates.io and the releases page, and phase 1 is summarised in `docs/completed_plan.md`.

**Existing tests affected**: any that expect an error for each of two entry files that share one text that is over, or the 10,000 placeholder. Record each in D-025.
