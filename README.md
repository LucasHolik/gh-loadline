# Loadline

Loadline keeps the documents that AI coding agents rely on small, linked and current. It works in any Git repository, whatever the language, using plain Markdown files.

Repositories built with AI agents collect instruction files, plans, decision logs and bug lists that grow with every task. Agents then load far more than they need, or miss the one entry that mattered. Loadline is a command line tool being built to check those files, so that keeping them small does not depend on anyone remembering.

Loadline checks size, structure and links. It cannot tell whether a document is true.

A load line is the mark on a ship's hull showing how much it can safely carry.

## Status

In early development. Two commands work so far: `check`, and `context`, which is not released yet. Their text may change in any version, while their [JSON](#json) and exit codes are meant to stay the same.

## Install

Loadline needs [Git](https://git-scm.com). It runs on Linux, macOS and Windows, on both Intel or AMD and ARM processors.

With the [GitHub CLI](https://cli.github.com), signed in with `gh auth login`:

```sh
gh extension install LucasHolik/gh-loadline
gh loadline check
```

The examples below use `loadline`, so write `gh loadline` instead.

With Rust 1.88 or later:

```sh
cargo install loadline
```

`cargo binstall loadline` does the same without building anything, if you have [cargo-binstall](https://github.com/cargo-bins/cargo-binstall).

Or download a binary from the [releases page](https://github.com/LucasHolik/gh-loadline/releases). Each is a single file that needs nothing else but Git. `darwin` is macOS, `arm64` is Apple Silicon and other ARM processors, and `amd64` is Intel and AMD. Rename it to `loadline`, or `loadline.exe` on Windows, and put it in a folder on your `PATH`. On Linux and macOS, make it executable with `chmod +x loadline`. The binaries are not notarised by Apple, so macOS may refuse to open one that a browser downloaded. If so, run `xattr -d com.apple.quarantine loadline`.

## Use

Run `loadline check` anywhere in a Git repository. It estimates the tokens in every file that agents load without being asked, and fails if any of them is over its limit, which is 4,000 unless you [set another](#limits). These are `AGENTS.md`, `CLAUDE.md` and `GEMINI.md` in any folder, and `.github/copilot-instructions.md`. Names must match exactly. The size of a file includes everything it imports.

```console
$ loadline check
ok: CLAUDE.md 2,903 tokens with 1 import, AGENTS.md 2,900 tokens, web/AGENTS.md 810 tokens and 2 more (limit 4,000, estimated)
```

The estimate is characters divided by 4, rounded up. Files that Git ignores are not checked, unless Git already tracks them. Neither are submodules and other nested repositories, so run Loadline inside those separately.

Loadline only reads files, and never runs a program named in the repository's Git config. It follows symlinks, including those that Git on Windows checks out as small text files, but never out of the repository. A symlink that is broken or leads outside is reported as a problem.

### Limits

To set limits for any files, put a `loadline.toml` at the top of the repository:

```toml
version = 1

[limits]
"AGENTS.md" = 3000         # only the one at the top
"web/**/AGENTS.md" = 2000  # every AGENTS.md in web
"docs/**" = 8000           # everything in docs, except
"docs/plan.md" = 5000      # this file
```

Each limit is in estimated tokens. Each key is a path from the top of the repository, in quotes and with forward slashes on every platform. Upper and lower case differ. There are two wildcards:

- `*` is any text within one file or folder name.
- `**` is any number of folders, or everything in a folder.

Brackets are ordinary characters. Braces and `?` are errors, so write one line for each choice, or `*`.

If several keys match a file, the most specific one wins, wherever it is in the list: the file's exact path, then a key with wildcards that ends in its full name, such as `**/AGENTS.md`, then any other. Between two of the same kind, the one with more characters that are not wildcards wins, then yours over a default, then the smaller limit.

The defaults are keys too: `**/AGENTS.md`, `**/CLAUDE.md`, `**/GEMINI.md` and `.github/copilot-instructions.md`. So `"web/**" = 8000` does not loosen the limit of any `AGENTS.md`, but `"web/**/AGENTS.md" = 8000` does.

Only the files that agents load without being asked include their imports. Any other file is measured alone, whether or not it is Markdown. Binary files are skipped if only a key with a wildcard matches them, and the last line says how many. If the files have different limits, each is shown with its own, nearest to its limit first:

```console
$ loadline check
ok: AGENTS.md 2,900 of 3,000 tokens, CLAUDE.md 2,903 of 4,000 tokens with 1 import, docs/plan.md 2,320 of 5,000 tokens and 1 more (estimated)
```

A mistake in `loadline.toml` stops the check with exit code 2, and the message gives the line. A key that matches no file only gets a warning, with or without wildcards. So does a key that names a folder instead of the files in it, and a `loadline.toml` that Git ignores, which still applies, because other machines would not have it. A key that matches files but always loses to a more specific one gets no warning.

### Imports

Agents such as Claude Code and Gemini CLI replace `@docs/rules.md` in an entry file with the contents of that file. Loadline follows these imports as Claude Code documents them:

- An import starts the text or follows a space. Paths are relative to the file that has the import, or to its target if that file is a symlink. A space in a path is written as `\ `.
- Code spans, code blocks and HTML comments are skipped, so put backticks around a path to mention it without importing it.
- Up to four imports in a row are followed. Each file counts once for each entry file, and files that Git ignores count too.
- Imports are not followed from `.github/copilot-instructions.md`, because Copilot does not document them.

Each import that is not counted is named, with the reason. One that is probably a mistake, such as a missing Markdown file, is a warning. One in the home folder, or elsewhere outside the repository, is a note. So is a missing file that Git ignores, such as `CLAUDE.local.md`, because it may exist on other machines. Other text after an `@` that matches no file, such as `@name`, is ignored.

### Records

This part is not released yet. It arrives in 0.2.0, and 0.1.0 refuses a `[records]` table.

A record is one decision, bug or edge case in a Markdown file of its own, such as `docs/decisions/D-012-keep-sessions-in-cookies.md`:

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

`id`, `title` and `status` are required, and other fields are allowed. The name of the file starts with the ID. A file in the folder without an ID in its name or an `id:` that starts like one is not a record, and neither is one whose name starts with `_`. These types are built in:

| Type | IDs | Folder | Statuses |
| --- | --- | --- | --- |
| `decision` | `D-001` | `docs/decisions` | open, accepted, superseded, withdrawn |
| `bug` | `B-001` | `docs/bugs` | open, fixed, wontfix |
| `edge-case` | `E-001` | `docs/edge-cases` | open, handled, withdrawn |

`loadline check` looks at records only if `loadline.toml` has a `[records]` table, which may be empty. Without it, a note says that there are records that are not checked, and nothing about them can fail.

```toml
[records]
limit = 1500  # tokens for each record, unless a key in [limits] matches it. This is the default

[records.adr]  # a type of your own
prefix = "ADR"
folder = "docs/adr"
open = ["proposed"]
active = ["accepted"]
retired = ["superseded"]
```

A table such as `[records.bug]` changes a built-in type, and keeps whatever it does not mention. Open and active records still apply, and retired ones are history.

These are errors: frontmatter that is not valid YAML, a required field that is missing, a field given twice, a status that the type lacks, a date that does not exist, a file name that does not start with the ID, a record in the folder of another type, two records with one ID, and a record over its limit. So is a `supersedes` that names a missing record, forms a loop, or names a record whose status is not `superseded`, and a `superseded` record that nothing supersedes. A title that YAML cuts short at a `#` is a warning. A folder that the table names but that has no files is a note, in case it is mistyped.

With the table, `check` also finds what leads nowhere:

- **Paths**: a pattern in the `paths` of an open or active record that matches no file is an error. Patterns follow the rules of [limits](#limits).
- **Citations**: an ID such as `D-012` in any file, as a whole word. One that no record has is an error in a record, an entry file or a Markdown file with a limit. Anywhere else it is a warning, because it may be unrelated text. Only prefixes that some record uses count. Put backticks around an ID in Markdown that is only an example.
- **Superseded records**: a file that is not Markdown, or an entry file, gets a warning if it cites one, with the record that replaced it.
- **Links**: a relative link to a missing file is an error in a record, an entry file or a Markdown file with a limit. Upper and lower case must match, as they must on GitHub. Web addresses, headings, absolute paths and links out of the repository are not checked.

### Context

This command is not released yet. It arrives in 0.2.0.

`loadline context src/auth/login.rs` prints every open and active [record](#records) that applies to a file or folder, so that whoever is about to change it knows what was decided and what is broken. It needs no `loadline.toml`. A record applies if the file cites its ID, or a pattern in its `paths` matches. The file does not have to exist yet.

```console
$ loadline context src/auth/login.rs
1 record applies to src/auth/login.rs.

## D-012: Keep sessions in cookies
accepted, 2026-12-24, docs/decisions/D-012-keep-sessions-in-cookies.md
Why: matches src/auth/**

  Why this was chosen, and what was ruled out.
```

Open records come first, then those that the file cites, then those with the most specific pattern, then the newest. A citation of a superseded record leads to the one that replaced it, or a line says that it is not known.

The output is never longer than `--limit`, which is 4,000 estimated tokens unless you set another. Records that fit are printed whole. The others are listed or counted, never left out in silence. So are records that cannot be read, cited IDs that no record has, and what could not be looked at, such as files that a sparse checkout left out, or submodules.

| Option | Meaning |
| --- | --- |
| `--changed` | Ask about every file changed on this branch and in the working tree. The first line says what they were compared with. It uses no network. |
| `--all` | Include retired records. |
| `--limit <TOKENS>` | The most to print, from 500. |
| `--json` | Print one [JSON object](#json-of-context) with the same content, within the same limit. |

The exit code is 0 whether or not a record applies, and 2 as for `check`.

### Errors, warnings and notes

- `error:` fails the check. A file is over its limit, or cannot be measured. If a file is over its limit only because it is a link to, or imports, another file that has an error, that error names it instead.
- `warning:` is probably a mistake that somebody can fix. It fails the check only with `--strict`, which suits CI.
- `note:` is only information, such as Markdown files over 25,000 tokens that have no limit, except changelogs and release notes. It never fails the check.

At most ten of each kind are shown, and a line says how many more there are. `--json` has them all.

Loadline reads no file over 10 MiB. A larger text file is an error if it has a limit or an entry file imports it.

| Exit code | Meaning |
| --- | --- |
| 0 | Everything is fine, or there is nothing to check |
| 1 | Errors were found, or warnings with `--strict` |
| 2 | Wrong usage, a mistake in `loadline.toml`, or a failure such as no Git repository |

### JSON

`loadline check --json` prints one JSON object on one line, even if the check cannot run. Only wrong usage of the command line prints none. The exit codes are the same.

| Field | Meaning |
| --- | --- |
| `version` | The version of this format, now 1. It changes only if a field or kind is removed or changes meaning. New ones may appear without it, so ignore any that you do not know. |
| `status` | `passed`, `failed`, or `error` if the check could not run. |
| `findings` | Each has a `severity`, a `kind`, a `message` and a `next_step`. Most have the `path` of the file to change. Those about a record or its folder, a link or a citation have the `line`, unless it is about something that is not there. Those about an import have the `import`, without the `@` or the punctuation after it, and those about a limit in `loadline.toml` have the `line`. One about a file over its limit may have `also_loaded_by`, the paths of the other files that it names. |
| `files` | The `path`, `tokens`, `limit` and `import_count` of each file measured. `tokens` includes the imports. A file is left out if its size is unknown, because it cannot be read or something it imports is too large to read. `import_count` counts each file once, with those that imports lead to. |
| `binary_files_skipped` | How many binary files only a key with a wildcard matched. |
| `error` | Only with the status `error`, in place of the last three. It has a `message`, and for a mistake in `loadline.toml` also the `path` and usually the `line`. |

Fields that do not apply are left out. A `path` is the real one, except that bytes that are not Unicode are replaced. A `message` has control characters replaced, so that it is safe to print, though one that quotes Git may have several lines.

| Severity | Kinds |
| --- | --- |
| `error` | `file-over-limit`, `file-too-large-to-read`, `file-unreadable`, `import-too-large-to-read`, `record-no-frontmatter`, `record-invalid-frontmatter`, `record-missing-field`, `record-invalid-field`, `record-wrong-name`, `record-wrong-folder`, `record-duplicate-id`, `record-supersedes-missing`, `record-supersedes-loop`, `record-not-superseded`, `record-superseded-by-none`, `pattern-matches-nothing`, `link-broken`, `citation-missing-in-document` |
| `warning` | `import-missing`, `import-broken-link`, `import-backslash`, `import-too-deep`, `import-not-a-file`, `import-unreadable`, `limit-matches-nothing`, `limit-on-folder`, `config-ignored`, `record-title-cut`, `citation-missing-elsewhere`, `citation-superseded` |
| `note` | `import-binary`, `import-from-home`, `import-from-outside`, `import-ignored`, `large-file`, `git-warning`, `record-not-checked`, `record-folder-empty`, `citations-not-checked` |

### JSON of `context`

The first two fields and `error` are those of `check`. If the command could run, `status` is `passed`.

| Field | Meaning |
| --- | --- |
| `paths` | The paths that were named. A folder ends with `/`, and the top of the repository is `./`. |
| `changed_paths` | The files changed, with `--changed`. A submodule at another commit is the path of its folder, without a slash at the end. |
| `compared_with` | What changed files were compared with, with `--changed`. |
| `records` | The records printed, best first. Each has an `id`, `title`, `status`, `group` (`open`, `active` or `retired`), `path`, `tokens`, `reasons` and `body`, and a `date` if it has one. |
| `reasons` | In each record. Each has a `kind`: `citation` with the `path` and `line`, and `replaced_id` if that record was superseded, or `pattern` with the `pattern`. `more_reasons`, next to it, counts the others. |
| `left_out` | Records that apply but did not fit, in the same form without the `body`. |
| `limit`, `limit_for_all` | The limit used, and one at which every record is printed, if some did not fit. Other lists may still be cut there. |
| `retired_left_out` | How many retired records apply too, without `--all`. |
| `unreadable` | Records that might apply but cannot be used. Each has a `path`, a `message` and a `next_step`, and if known an `id` and a `line`. `more_problems` counts its other mistakes. |
| `unreplaced_records` | Superseded records that are cited, but whose replacement is not known. Each has the `id`, the `path` and `line` that cite it, and if they apply `replaced_id`, the ID cited there, and `perhaps_by`, the files that may be the replacement. |
| `no_records_in` | The folders where Loadline looked, if it found no records at all. |
| `missing_records` | IDs that are cited but that no record has, each with an `id`, `path` and `line`. |
| `missing_paths`, `gaps` | Paths that do not exist, and sentences that say what could not be looked at. |
| `cut` | For each list above that was cut to stay within the limit, how many entries are missing. |

## Not done yet

- Commands to show, create and renumber records, and to see the state of a repository.

The [rough plan](https://github.com/LucasHolik/gh-loadline/blob/main/docs/rough_plan.md) says what is coming, and the [specification](https://github.com/LucasHolik/gh-loadline/blob/main/docs/spec.md) says how it should behave.

## Contributing

[ARCHITECTURE.md](https://github.com/LucasHolik/gh-loadline/blob/main/ARCHITECTURE.md) maps the code. [AGENTS.md](https://github.com/LucasHolik/gh-loadline/blob/main/AGENTS.md) explains how AI agents work on this repository, and has the commands to build and test it.

## Licence

[MIT](https://github.com/LucasHolik/gh-loadline/blob/main/LICENSE)
