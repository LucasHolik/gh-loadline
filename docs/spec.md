# Loadline specification

This is the living specification. The overseer keeps it current: when a better idea replaces something here, change this file and record why in a [decision](decisions/).

## What it is

Loadline keeps the documents that AI coding agents rely on small, linked and current. It works in any Git repository, whatever the language, using plain Markdown files. A load line is the mark on a ship's hull showing how much it can safely carry.

The problem: repositories built with AI agents collect instruction files, plans, decision logs and bug lists that grow with every task. Agents then load far more than they need, or miss the one entry that mattered. Asking them in prose to keep files short fails, because nothing checks it.

Loadline:

1. Enforces size limits on the files agents load, with a check that fails.
2. Finds the records that matter for a piece of code, given its path.
3. Checks the links between records, code and documents.

Other tools store decisions, rank documents by search or lint Markdown. Loadline's centre is `loadline context <path>`: one lookup from a code path to every decision, bug and edge case that applies to it, within a fixed size.

## Principles

- Useful with no setup: `loadline check` helps in a repository that has never heard of Loadline.
- Plain files first: records can be read, edited and reviewed without the tool. Removing it loses nothing.
- Deterministic: same files, same result. No LLM, network access, telemetry or checks that depend on today's date.
- Never silent: if output is cut to fit a limit, say what was left out and how to see it.
- Few commands and sensible defaults. Each new command or setting must earn its place.
- Errors name the file, the problem and the next step, because agents read them.

Not in scope: databases, embeddings, MCP servers, LLM calls, task scheduling, agent orchestration, a web interface, general Markdown style linting.

Loadline checks size, structure and links. It cannot tell whether a document is true, and the README must say so.

## Starting decisions

- Rust, stable toolchain, one binary called `loadline`.
- The repository is meant to be named `gh-loadline`, because `gh extension install` requires the `gh-` prefix. The project and crate are called `loadline`.
- MIT licence.
- Requires Git, and runs the installed `git` program so ignore rules, worktrees and branches behave correctly.
- One Markdown file per record, with YAML frontmatter, which GitHub displays well. It is read with `saphyr-parser` (D-026), and D-027 says which files are records.
- Config in `loadline.toml`.
- No archive folder. Status separates current records from history, so paths stay stable. An accepted decision still applies, so it is not history.
- No committed index, because it would conflict on nearly every branch. `loadline status` prints one.
- Sequential IDs such as `D-012`, easy to say and to cite in code comments.
- Sizes in estimated tokens: characters divided by 4, rounded up. Line counts mislead, because one line can be very long.

## Installing

- Main route: `gh extension install <owner>/gh-loadline`, then `gh loadline check`.
- Cargo: `cargo install loadline`, or `cargo install --git <repository URL>` for the latest code.
- Manual download from the releases page.

Notes:

- Release assets need gh's `OS-ARCHITECTURE` suffix, using its names (such as `darwin-arm64`, `linux-amd64`, `windows-amd64.exe`). Cover macOS, Linux and Windows on arm64 and amd64 where practical. Linux binaries should run on old and minimal distributions.
- Cloud sessions may not be able to push tags. Prefer one release workflow that runs when the version in Cargo.toml changes on main, then tests, builds, tags, creates the GitHub release and publishes the crate in the same run. Make it safe to re-run if one step fails. A tag pushed with the default workflow token does not start another workflow.
- Give workflows the least permissions they need, and pin third-party actions to commit SHAs.
- Do not assume a gh extension is on the PATH.
- `init` may suggest, but never set, the alias `git config --global alias.loadline '!gh loadline'`. Git runs these aliases from the top of the repository and puts the original folder in GIT_PREFIX, so resolve relative paths with that and test it from a subfolder.

## Records

| Type | Prefix | Folder | Open | Active | Retired |
| --- | --- | --- | --- | --- | --- |
| Decision | D | docs/decisions/ | open | accepted | superseded, withdrawn |
| Bug | B | docs/bugs/ | open | none | fixed, wontfix |
| Edge case | E | docs/edge-cases/ | open | handled, accepted | withdrawn |

Types are data, not code. A repository can change folders and prefixes, or add its own type, in the config.

Example, `docs/decisions/D-012-keep-sessions-in-cookies.md`:

```markdown
---
id: D-012
title: Keep sessions in cookies
status: accepted
date: 2026-12-24
paths:
  - src/auth/**
supersedes:
  - D-004
---

Why this was chosen, and what was ruled out.
```

- `id`, `title` and `status` are required. `date`, `paths` and `supersedes` are optional.
- `paths` are globs from the top of the repository, using forward slashes on every platform.
- Unknown fields are allowed and never removed.
- The body is free-form. `new` starts it from a short template, which `_template.md` in the type's folder overrides.
- A citation is an ID in any tracked text file, such as `// See D-012`: a configured prefix, a hyphen and three or more digits, as a whole word, outside code spans and blocks if the file is Markdown. `ignore_ids_in` names files whose IDs are only examples, and cite nothing (D-048). Agents write these naturally, so `context` uses them as well as `paths`.

## Commands

Commands that only print data accept `--json`. Exit codes: 0 fine, 1 problems found, 2 wrong usage or internal failure.

`loadline check` is read-only. With no config it reports:

- estimated tokens in each agent entry file (AGENTS.md, CLAUDE.md, GEMINI.md, .github/copilot-instructions.md, including nested ones), following `@path` imports, because those are loaded too. Handle import loops and depth.
- entry files over the default limit, as errors
- what Git leaves after a merge conflict, in any of these files, a record or a file with a limit, as an error (D-050)
- probable mistakes, such as an import of a missing file, as warnings (D-019)
- other very large Markdown files, as notes that do not fail (D-024)

With a config it also reports files over the limits that it sets, as errors. With a `[records]` table in it (D-027) it also reports:

- errors: invalid frontmatter or status; a file name that does not match its ID; duplicate IDs; `supersedes` that is missing, looped or not matched by a `superseded` status; a glob on an open or active record that matches nothing; a managed document citing a missing record; a broken relative link in one. Managed means a record, an entry file or a Markdown file with a limit
- warnings: any other file citing a missing record, which may be unrelated text; code or an entry file citing a superseded record, naming its replacement

`--strict` makes warnings fail. A passing check prints one short line.

`loadline context <path>...` prints open and active records that apply to files or folders, by glob or by citation. `--changed` uses files changed on this branch and in the working tree. Default limit 4,000 tokens (`--limit`). Order: open, then cited, then most specific glob, then newest. Records that fit are printed in full, and the rest are listed by ID and title. `--all` includes retired records. If nothing applies, say so and exit 0.

`loadline show <id>...` prints records in full, with what replaced them. An ID that no record has fails with exit code 1 and the nearest one.

`loadline status` shows open records, counts, files nearest or over their limits, and records that `context .` does not find, on one screen (D-032).

`loadline new <type> "<title>"` creates a record with the next free ID and prints its path. Options: `--path`, `--status`, `--supersedes`, which also marks the old record superseded and takes over its `paths` unless some are given. To avoid clashes the ID is above every record in the working tree and in every local and remote-tracking branch, without fetching, and above every ID that a Markdown file here mentions (D-034). It prints nothing else on stdout, and says what `check` finds that it did not before (D-033).

`loadline renumber <file>` fixes a clash after a merge. It lists citations of the old ID for review rather than rewriting them.

`loadline init` is safe to run twice, never overwrites a person's text, and has `--dry-run`. It:

- writes `loadline.toml` if there is none, with the `[records]` table only if `check` passes with it apart from lengths. Otherwise it says why, and prints the table
- adds or updates one marked block of about ten lines in AGENTS.md, telling agents to run `context` before changing code, `check` before committing, `new` to record something, and never to raise a limit without a person's agreement
- creates CLAUDE.md containing `@AGENTS.md` only if there is no CLAUDE.md, and no other AGENTS.md that Claude Code would then no longer read (D-043)
- writes the baseline, even with no entries. If there is one, only the text that `init` itself writes gets more room
- with `--hook`, installs a pre-commit hook. If a hook or hook manager exists, or `core.hooksPath` is set, it prints the lines to add instead (D-044). If Loadline is missing on a contributor's machine, the hook prints a notice and lets the commit through.

`loadline import <file>` splits a large Markdown log into records. It previews by default and writes only with `--write`. It handles headings such as `### D-012. Title` and list entries such as `- **E-073. Title.**`, takes the status from a `Status:` line of the entry or from section headings such as Open and Fixed, quotes what looks like another status, names logs whose IDs have other prefixes with the lines to add (D-045), keeps IDs and text exactly, apart from the white space that Prettier needs (D-055), lists what it could not place, and never deletes the original. `--status` is the status of entries that the headings give none. A file without entries fails with exit code 2 (D-039). `--write` creates all records or none, corrects relative links so that they lead where they led before, gives long records that it creates an entry if there is a baseline, and prints what to do next. Running it twice is safe (D-040).

## Limits

```toml
version = 1

[limits]
"AGENTS.md" = 4000
"ARCHITECTURE.md" = 5000
"docs/plan.md" = 5000

[records]
limit = 1500
ignore_ids_in = ["tests/**"]
```

Keys may be globs, and the most specific wins. The entries of `ignore_ids_in` may be globs too. Test the defaults against realistic repositories and adjust them.

A check that fails on day one gets switched off. So `init` writes a baseline file, `loadline-baseline.toml`, with the current size of each file already over its limit. Those files may shrink but not grow. `loadline baseline` lowers recorded sizes and removes entries that are no longer needed, and never raises them. `import --write` adds entries only for records that it creates (D-040), and `init` adds or raises one only for its own text (D-043). Raising one means editing the file by hand, which shows up in review.

```toml
version = 1

[files]
"AGENTS.md" = 6400
"docs/decisions/D-012-keep-sessions-in-cookies.md" = 2100
```

Each key is the exact path of one file, and each number its estimated tokens, with its imports if it is an entry file. `check` counts these files in its last line, so that nobody forgets them, and warns about entries that are no longer needed. Up to 250 tokens of the frontmatter of a record do not count as growth, so that `paths` can be added to one that was imported. The rest is in D-038.

## Safety and quality

- Never run code from the repository being checked, or follow a symlink or import out of it.
- Strip terminal control characters from printed repository content.
- Handle CRLF, Windows paths, spaces and non-English file names, binary and very large files, worktrees, submodules, shallow clones, empty repositories and running from a subfolder.
- `check` on 5,000 files should take about a second on a laptop. Measure it.
- Few, well-maintained dependencies, each recorded.
- Tests build temporary Git repositories and check real output.

## Phases

0. Name claim: publish 0.0.1 to crates.io, a small but working `loadline check` that reports the estimated tokens in AGENTS.md and CLAUDE.md.
1. Check: `check` with no config, limits from a config, `--json`, the full release workflow. Release v0.1.0.
2. Records: format, record and link checks, `new`, `show`, `status`, `context`, `renumber`. Release v0.2.0.
3. Adoption: `init`, baseline, hook, `import`. Release v0.3.0.
4. Use it on itself: import this repository's own docs/ logs, replace the matching rules in AGENTS.md with Loadline's block, fix what that teaches you, and write a README for strangers. Release v0.4.0. Hold v1.0.0 until the user has used it in another repository.

It works if: install to first useful output takes under a minute; agents run `context` without being reminded and it finds records they would have missed; entry files stop growing; AGENTS.md gets shorter. If that is not true after phase 4, say so honestly rather than adding features.

Later, only if wanted: npm, a GitHub Action, Homebrew, default limits for `SKILL.md` and other agent files, and a Claude Code hook that supplies `context` when an agent opens a file.
