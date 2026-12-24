# Loadline

Loadline keeps the documents that AI coding agents rely on small, linked and current. It works in any Git repository, whatever the language, using plain Markdown files.

Repositories built with AI agents collect instruction files, plans, decision logs and bug lists that grow with every task. Agents then load far more than they need, or miss the one entry that mattered. Loadline is a command line tool being built to check those files, so that keeping them small does not depend on anyone remembering.

Loadline checks size, structure and links. It cannot tell whether a document is true.

A load line is the mark on a ship's hull showing how much it can safely carry.

## Status

In early development. One command works so far, and its output may change.

## Install

Loadline needs [Git](https://git-scm.com), and Rust 1.88 or later to build it.

```sh
cargo install loadline
```

## Use

Run `loadline check` anywhere in a Git repository. It estimates the tokens in the AGENTS.md and CLAUDE.md at the top of the repository, and fails if either is over 4,000.

```console
$ loadline check
ok: AGENTS.md 2,900 tokens, CLAUDE.md 3 tokens (limit 4,000, estimated)
```

The estimate is characters divided by 4, rounded up. Loadline only reads files, and never follows a symlink out of the repository. A symlink that is broken or leads outside is reported as a problem.

| Exit code | Meaning |
| --- | --- |
| 0 | Everything is fine, or there is nothing to check |
| 1 | Problems were found |
| 2 | Wrong usage, or a failure such as no Git repository |

## Not done yet

- Imports such as `@docs/rules.md` are not followed, so a file that uses them costs more than the size shown.
- AGENTS.md and CLAUDE.md files in subfolders are not checked, and neither are the entry files of other agents.
- The limit cannot be changed.

The [rough plan](https://github.com/LucasHolik/loadline/blob/main/docs/rough_plan.md) says what is coming, and the [specification](https://github.com/LucasHolik/loadline/blob/main/docs/spec.md) says how it should behave.

## Contributing

[ARCHITECTURE.md](https://github.com/LucasHolik/loadline/blob/main/ARCHITECTURE.md) maps the code. [AGENTS.md](https://github.com/LucasHolik/loadline/blob/main/AGENTS.md) explains how AI agents work on this repository, and has the commands to build and test it.

## Licence

[MIT](https://github.com/LucasHolik/loadline/blob/main/LICENSE)
