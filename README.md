# Loadline

Loadline keeps the documents that AI coding agents rely on small, linked and current. It is a command line tool for any Git repository, in any language, and works on plain Markdown files. A load line is the mark on a ship's hull showing how much it can safely carry.

## The problem

Work with AI agents for a while, and the repository fills with instructions, plans, decision logs and bug lists. Agents load `AGENTS.md` or `CLAUDE.md` in every session, so each line that is added costs something every time, and asking them to keep it short is unreliable. What they do not load, they may miss: a decision from last month is in a log that nobody opened, so an agent undoes it.

## How it works

Loadline keeps two kinds of document apart:

- **Entry files**, such as `AGENTS.md`, are loaded in every session. They hold the rules for every task, in at most 4,000 tokens.
- **Records** hold what matters only for some of the code. Each is a Markdown file about one thing, of at most 1,500 tokens, with an ID, a status and the paths that it applies to.

Records have three types:

| Type | What it says | Current while | History once |
| --- | --- | --- | --- |
| Decision | What was chosen, why, and what was ruled out | `open`, `accepted` | `superseded`, `withdrawn` |
| Bug | What is broken, and how to cause it | `open` | `fixed`, `wontfix` |
| Edge case | An unusual situation, and what the code should do | `open`, `handled`, `accepted` | `withdrawn` |

`loadline context` prints what is current. The rest stays in its folder as history. `open` still needs a decision or work. An `accepted` decision applies until another replaces it (`superseded`) or it is dropped (`withdrawn`). An `accepted` edge case is known, and the code stays as it is. A `handled` one stays current, because a later change could break it.

Everything is in the repository, and [Records](#records) shows a whole record:

```text
AGENTS.md
loadline.toml
docs/
  decisions/D-001-keep-sessions-in-cookies.md
  bugs/B-001-login-fails-if-the-clock-of-the-server-is-behind.md
  edge-cases/E-001-a-csv-file-with-no-rows.md
```

Work has three steps:

1. **Before a change**, the agent runs `loadline context <path>` and reads the records that apply.
2. **With the change, in the same commit**, you or the agent record each new decision, bug or edge case, and edit the status of any that is settled.
3. **Before the commit and in CI**, `loadline check` fails if an entry file or a record is too long, or a record is broken.

You can [change limits, folders and statuses, or add types](https://github.com/LucasHolik/gh-loadline/blob/main/docs/reference.md#records).

## An example

`AGENTS.md` has grown for months. A check says so:

```console
$ loadline check
error: AGENTS.md is 6,400 tokens, over the limit of 4,000 (estimated). Shorten it, or move detail that is not needed for every task into other files and mention them by path.
failed: 1 problem
```

Here an agent is about to change `src/auth/login.rs`, and asks first:

```console
$ loadline context src/auth/login.rs
2 records apply to src/auth/login.rs.

## B-001: Login fails if the clock of the server is behind
open, 2026-12-26, docs/bugs/B-001-login-fails-if-the-clock-of-the-server-is-behind.md
Why: matches src/auth/login.rs

  A new session then counts as expired. Seen twice in production, not fixed yet.

## D-001: Keep sessions in cookies
accepted, 2026-12-26, docs/decisions/D-001-keep-sessions-in-cookies.md
Why: matches src/auth/**

  Browsers send them for us, and any script on the page can read what is in local
  storage, which was the other choice.
```

A record is found by its paths, or because the code cites its ID, as in `// See D-001`. The output has at most 4,000 estimated tokens, unless you ask for more, and says what it left out.

## Is it for you?

It helps if agents do much of the work in a repository, and its instructions or logs keep growing. If you have one short `AGENTS.md` and no decisions to remember, you do not need it.

- It checks size, structure and links. **It cannot tell whether a document is true.**
- `loadline init` adds lines to `AGENTS.md` that ask agents to write records and run `loadline context`, but nothing forces them.
- Token counts are estimates: characters divided by 4, rounded up.
- It uses no AI, no network and no telemetry. If you remove it, your records are still plain Markdown files.
- It is young. The text that commands print may change in any version, while the JSON and the exit codes are meant to stay the same.

## Start

Loadline runs on Linux, macOS and Windows, on Intel, AMD and ARM processors. You need [Git](https://git-scm.com) and the [GitHub CLI](https://cli.github.com), signed in with `gh auth login`. Or [install it without the GitHub CLI](#other-ways-to-install). In your repository, run:

```sh
gh extension install LucasHolik/gh-loadline
gh loadline check
gh loadline init
```

`check` needs no setup, and changes nothing. It looks at every `AGENTS.md`, `CLAUDE.md`, `GEMINI.md` and `.github/copilot-instructions.md`. Each may have 4,000 tokens, together with the files that it pulls in with a line such as `@docs/rules.md`. You can [set other limits](https://github.com/LucasHolik/gh-loadline/blob/main/docs/reference.md#limits), for any file.

`init` sets up the rest, then says what to do next. Add `--dry-run` to see first what it would write:

- `AGENTS.md`: about ten lines at the end that tell agents when to use Loadline. The file is created if there is none, and what you wrote in it stays as it is.
- `CLAUDE.md`: created with the line `@AGENTS.md`, so that Claude Code reads the same rules, unless there is one or it would do harm. If you have one without that line, the output says what to add.
- `loadline.toml`: the settings.
- `loadline-baseline.toml`: a list of the files that are [too long already](#files-that-are-too-long-already), so that they no longer fail the check.

Commit these files. This page writes `loadline` for short. With the GitHub CLI, type `gh loadline`.

### Records

To create one:

```sh
loadline new decision "Keep sessions in cookies" --path "src/auth/**" --status accepted
```

Open the file that it prints, and write the reason in place of the comment at the end:

```markdown
---
id: D-001
title: Keep sessions in cookies
status: accepted
date: 2026-12-26
paths:
  - src/auth/**
---

Browsers send them for us, and any script on the page can read what is in local
storage, which was the other choice.
```

For the other types, write `bug` or `edge-case`. Without `--status`, a record starts as `open`. When a bug is fixed, change its status to `fixed` in the file. If a decision is replaced, add `--supersedes D-001` when you create the new one, which marks the old one.

### If you have a log already

If you keep decisions or bugs in one long Markdown file, `loadline import docs/decisions.md` shows the records that it would become, and writes them only if you add `--write`. Entries need an ID, such as `### D-012. Title`. If yours start with `BUG` or `ADR`, it prints the lines that `loadline.toml` needs first. Then do what it prints, and give the records `paths`, so that `context` finds them.

### Files that are too long already

`init` lists these files with their sizes in `loadline-baseline.toml`. They fail `check` only if they grow. After you shorten one, `loadline baseline` lowers its number, or removes it from the list once it is short enough.

## Every day

| Command | What it does |
| --- | --- |
| `loadline context <path>` | Prints what applies to a file or folder. `--changed` asks about everything changed on this branch. |
| `loadline check` | Fails if a file is too long. With a `[records]` table in `loadline.toml`, which `init` writes once nothing stands in its way, also if a record is broken, or a link or ID in a record or `AGENTS.md` leads nowhere. |
| `loadline new <type> "<title>"` | Creates a record with the next free ID. |
| `loadline show D-001` | Prints records by ID. |
| `loadline status` | Shows open records, and the files nearest to their limits. |

The [reference](https://github.com/LucasHolik/gh-loadline/blob/main/docs/reference.md) has the other commands and every rule. For scripts, `check`, `context`, `show` and `status` have [`--json`](https://github.com/LucasHolik/gh-loadline/blob/main/docs/json.md).

## In CI

For GitHub Actions, save this as `.github/workflows/loadline.yml`:

```yaml
name: Loadline
on:
  pull_request:
  push:
    branches: [main]
permissions:
  contents: read
jobs:
  check:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
      - run: gh extension install LucasHolik/gh-loadline
        env:
          GH_TOKEN: ${{ github.token }}
      - run: gh loadline check
```

Elsewhere, install it and run `loadline check`, which exits with 1 on a problem. With `--strict`, it also fails on warnings.

## Before each commit

`loadline init --hook` makes `git commit` run the check first, in this clone, on the files as they are on disk. If you use Husky, pre-commit or another manager of hooks, it prints what to add to yours instead. To commit once without the check, use `git commit --no-verify`.

## Other ways to install

- With Rust 1.88 or later: `cargo install loadline`. Or `cargo binstall loadline`, which builds nothing, if you have [cargo-binstall](https://github.com/cargo-bins/cargo-binstall).
- Without either: [download a binary](https://github.com/LucasHolik/gh-loadline/blob/main/docs/reference.md#installing-by-hand).

## More

- [Reference](https://github.com/LucasHolik/gh-loadline/blob/main/docs/reference.md): every rule in detail
- [Release notes](https://github.com/LucasHolik/gh-loadline/releases)
- [ARCHITECTURE.md](https://github.com/LucasHolik/gh-loadline/blob/main/ARCHITECTURE.md) maps the code, and [AGENTS.md](https://github.com/LucasHolik/gh-loadline/blob/main/AGENTS.md) says how to build, test and change it

## Licence

[MIT](https://github.com/LucasHolik/gh-loadline/blob/main/LICENSE)
