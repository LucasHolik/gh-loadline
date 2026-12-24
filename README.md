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

Run `loadline check` anywhere in a Git repository. It estimates the tokens in every file that agents load without being asked, and fails if any of them is over 4,000. These are `AGENTS.md`, `CLAUDE.md` and `GEMINI.md` in any folder, and `.github/copilot-instructions.md`. Names must match exactly. The size of a file includes everything it imports.

```console
$ loadline check
ok: CLAUDE.md 2,903 tokens with 1 import, AGENTS.md 2,900 tokens, web/AGENTS.md 810 tokens and 2 more (limit 4,000, estimated)
```

The estimate is characters divided by 4, rounded up. Files that Git ignores are not checked, unless Git already tracks them. Neither are submodules and other nested repositories, so run Loadline inside those separately.

Loadline only reads files, and never runs a program named in the repository's Git config. It follows symlinks, including those that Git on Windows checks out as small text files, but never out of the repository. A symlink that is broken or leads outside is reported as a problem.

### Imports

Agents such as Claude Code and Gemini CLI replace `@docs/rules.md` in an entry file with the contents of that file. Loadline follows these imports as Claude Code documents them:

- An import starts the text or follows a space. Paths are relative to the file that has the import, or to its target if that file is a symlink. A space in a path is written as `\ `.
- Code spans, code blocks and HTML comments are skipped, so put backticks around a path to mention it without importing it.
- Up to four imports in a row are followed. Each file counts once for each entry file, and files that Git ignores count too.
- Imports are not followed from `.github/copilot-instructions.md`, because Copilot does not document them.

A line starting with `note:` names each import that is not counted, and why. Examples are a missing Markdown file, a binary file, and anything in the home folder or elsewhere outside the repository. Notes do not make the check fail. Other text after an `@` that matches no file, such as `@name`, is ignored.

| Exit code | Meaning |
| --- | --- |
| 0 | Everything is fine, or there is nothing to check |
| 1 | Problems were found |
| 2 | Wrong usage, or a failure such as no Git repository |

## Not done yet

- The limit cannot be changed.

The [rough plan](https://github.com/LucasHolik/loadline/blob/main/docs/rough_plan.md) says what is coming, and the [specification](https://github.com/LucasHolik/loadline/blob/main/docs/spec.md) says how it should behave.

## Contributing

[ARCHITECTURE.md](https://github.com/LucasHolik/loadline/blob/main/ARCHITECTURE.md) maps the code. [AGENTS.md](https://github.com/LucasHolik/loadline/blob/main/AGENTS.md) explains how AI agents work on this repository, and has the commands to build and test it.

## Licence

[MIT](https://github.com/LucasHolik/loadline/blob/main/LICENSE)
