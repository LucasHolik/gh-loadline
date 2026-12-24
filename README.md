# Loadline

Loadline keeps the documents that AI coding agents rely on small, linked and current. It works in any Git repository, whatever the language, using plain Markdown files.

Repositories built with AI agents collect instruction files, plans, decision logs and bug lists that grow with every task. Agents then load far more than they need, or miss the one entry that mattered. Loadline is a command line tool being built to check those files, so that keeping them small does not depend on anyone remembering.

Loadline checks size, structure and links. It cannot tell whether a document is true.

A load line is the mark on a ship's hull showing how much it can safely carry.

## Status

In early development. There are no working commands yet. The [rough plan](docs/rough_plan.md) says what is coming, and the [specification](docs/spec.md) says how it should behave.

## Contributing

[ARCHITECTURE.md](ARCHITECTURE.md) maps the code. [AGENTS.md](AGENTS.md) explains how AI agents work on this repository, and has the commands to build and test it.

## Licence

[MIT](LICENSE)
