# Loadline

Loadline keeps the documents that AI coding agents rely on small, linked and current. It works in any Git repository, whatever the language, using plain Markdown files.

Repositories built with AI agents collect instruction files, plans, decision logs and bug lists that grow with every task. Agents then load far more than they need, or miss the one entry that mattered. Loadline is a command line tool that checks those files, so that keeping them small does not depend on anyone remembering. It also finds the decisions, bugs and edge cases that apply to the code an agent is about to change, prints as many as fit in a fixed size, and says what did not fit.

Loadline checks size, structure and links. It cannot tell whether a document is true.

A load line is the mark on a ship's hull showing how much it can safely carry.

## Status

In early development. The text that commands print may change in any version, while their [JSON](#json) and exit codes are meant to stay the same.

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

## Start

`loadline check` needs no setup. To set up the rest, run this anywhere in the repository:

```sh
loadline init --dry-run  # says what it would write
loadline init
```

It adds a block to `AGENTS.md`, and creates the other three files if they are missing. After the first run `loadline check` passes, unless something other than length was wrong before:

- `loadline.toml`, for [limits](#limits) and [records](#records). The `[records]` table is left out if `check` would fail with it, and the output says what to do first.
- One block of about ten lines in `AGENTS.md`, which is created if there is none. It tells agents when to use Loadline. Only the text between its two marks is ever replaced.
- `CLAUDE.md` with the line `@AGENTS.md`, if there is none. If that would stop Claude Code reading an `AGENTS.md` in a subfolder, it is left out. If you have one that does not import `AGENTS.md`, Claude Code does not see the block until you add that line, and the output says how.
- `loadline-baseline.toml`, the [baseline](#files-that-are-too-long-already), with every file that is too long already.

It is safe to run again, for example after an upgrade. `loadline init --hook` also runs the check [before each commit](#before-each-commit).

If you keep decisions or bugs in one long Markdown file, [`loadline import`](#splitting-a-log) splits it into records. The two commands can run in either order.

## Use

Run `loadline check` anywhere in a Git repository. It estimates the tokens in every file that agents load without being asked, and fails if any of them is over its limit, which is 4,000 unless you [set another](#limits). These are `AGENTS.md`, `CLAUDE.md` and `GEMINI.md` in any folder, and `.github/copilot-instructions.md`. Names must match exactly. The size of a file includes everything it imports. The check also fails if a merge conflict was left in one of these files, in a [record](#records) or in a file with a limit of its own.

```console
$ loadline check
ok: CLAUDE.md 2,903 tokens with 1 import, AGENTS.md 2,900 tokens, web/AGENTS.md 810 tokens and 2 more (limit 4,000, estimated)
```

The estimate is characters divided by 4, rounded up. Files that Git ignores are not checked, unless Git already tracks them. Neither are submodules and other nested repositories, so run Loadline inside those separately.

`init`, `import --write`, `new`, `renumber` and `baseline` write files, and the others only read. Loadline never runs a program named in the repository's Git config. It follows symlinks, including those that Git on Windows checks out as small text files, but never out of the repository. A symlink that is broken or leads outside is reported as a problem.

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

### Files that are too long already

A check that fails on its first day gets switched off. So `loadline init` lists every file that is over its limit in `loadline-baseline.toml`, with its size:

```toml
version = 1

[files]
"AGENTS.md" = 6400
```

`loadline import --write` adds the long records that it creates, if there is a baseline.

Such a file may stay so, but not grow. The last line of `check` counts them, so that nobody forgets them. After you shorten one, run `loadline baseline`, which lowers its number, or removes the entry once the file is within its limit. No command raises a number, except that `init` makes room for the text that it writes itself, and says so. To raise one, edit the file by hand, which shows in review.

Up to 250 tokens of the frontmatter of a record do not count as growth, so that you can add `paths` to a long one.

### Imports

Agents such as Claude Code and Gemini CLI replace `@docs/rules.md` in an entry file with the contents of that file. Loadline follows these imports as Claude Code documents them:

- An import starts the text or follows a space. Paths are relative to the file that has the import, or to its target if that file is a symlink. A space in a path is written as `\ `.
- Code spans, code blocks and HTML comments are skipped, so put backticks around a path to mention it without importing it.
- Up to four imports in a row are followed. Each file counts once for each entry file, and files that Git ignores count too.
- Imports are not followed from `.github/copilot-instructions.md`, because Copilot does not document them.

Each import that is not counted is named, with the reason. One that is probably a mistake, such as a missing Markdown file, is a warning. One in the home folder, or elsewhere outside the repository, is a note. So is a missing file that Git ignores, such as `CLAUDE.local.md`, because it may exist on other machines. Other text after an `@` that matches no file, such as `@name`, is ignored.

### Records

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
| `edge-case` | `E-001` | `docs/edge-cases` | open, handled, accepted, withdrawn |

An edge case that is `accepted` is known, and will stay as it is. Only `loadline check` needs a `loadline.toml` to look at records. The other commands do not.

`loadline check` looks at records only if `loadline.toml` has a `[records]` table, which may be empty. Without it, a note says that there are records that are not checked, and nothing about them can fail.

```toml
[records]
limit = 1500  # tokens for each record, unless a key in [limits] matches it. This is the default
ignore_ids_in = ["tests/**"]  # files where an ID is only an example. The default is none

[records.adr]  # a type of your own
prefix = "ADR"
folder = "docs/adr"
open = ["proposed"]
active = ["accepted"]
retired = ["superseded"]
```

`ignore_ids_in` lists files where text such as `D-001` means no record, such as tests with examples, generated files and vendored code. Paths and patterns follow the rules of [limits](#limits), and one that matches no file gets a warning. An ID in such a file counts for no command. So a real citation there is lost too, and a record that applies to such a file needs `paths`. If you ask `loadline context` about one by name, it says that its IDs were ignored. The fields of a record, links and sizes are checked as before.

A table such as `[records.bug]` changes a built-in type, and keeps whatever it does not mention. Open and active records still apply, and retired ones are history.

These are errors: frontmatter that is not valid YAML, a required field that is missing, a field given twice, a status that the type lacks, a date that does not exist, a file name that does not start with the ID, a record in the folder of another type, two records with one ID, and a record over its limit. So is a `supersedes` that names a missing record, forms a loop, or names a record whose status is not `superseded`, and a `superseded` record that nothing supersedes. A title that YAML cuts short at a `#` is a warning. A folder that the table names but that has no files is a note, in case it is mistyped.

With the table, `check` also finds what leads nowhere:

- **Paths**: a pattern in the `paths` of an open or active record that matches no file is an error. Patterns follow the rules of [limits](#limits).
- **Citations**: an ID such as `D-012` in any file, as a whole word. One that no record has is an error in a record, an entry file or a Markdown file with a limit. Anywhere else it is a warning, because it may be unrelated text. Only prefixes that some record uses count. Put backticks around an ID in Markdown that is only an example, and name other files with examples in `ignore_ids_in`.
- **Superseded records**: a file that is not Markdown, or an entry file, gets a warning if it cites one, with the record that replaced it.
- **Links**: a relative link to a missing file is an error in a record, an entry file or a Markdown file with a limit. Upper and lower case must match, as they must on GitHub. Web addresses, headings, absolute paths and links out of the repository are not checked.

### Creating records

`loadline new decision "Keep sessions in cookies" --path "src/auth/**"` writes a record with the next free ID and prints its path. The ID is above every record here and in any branch of this clone, and above every ID that a Markdown file here mentions. `--supersedes D-012` marks the old record superseded, and the new one takes over its `paths` unless you give `--path`. Repeat either option for more. A `_template.md` in the folder of the type gives the text, but not its fields.

If a merge leaves two records with one ID, `loadline renumber <file>` gives the newer one another, and lists what mentions the old ID for you to review.

Neither overwrites a file, writes through a symlink or out of the repository, stages anything or uses the network. If `check` would then find something that it did not find before, a message on stderr says so.

### Splitting a log

`loadline import docs/decisions.md` shows the records that a long Markdown log would become, and writes nothing. With `--write` it writes them, all or none, and prints what to do next, up to a passing `check`.

An entry is a heading that starts with an ID, such as `### D-012. Title`, with everything below it, or a list item such as `- **E-073. Title.** Text`. A line such as `Status: accepted` gives its status, or else the nearest heading above that is one, such as `## Open` or `## Fixed bugs`. `--status handled` is for entries that have neither. What looks like another status than an entry gets is listed, as far as Loadline can tell, so read that before you write.

If your IDs have other prefixes, such as `BUG-012`, the output has the lines for `loadline.toml` that make it work. `loadline init` names the logs that it is sure of, also with common prefixes such as `BUG` or `ADR`. It misses some, so try `import` on yours in any case.

Each record keeps the ID and the text of its entry. Relative links are corrected so that they lead where they led before. Every line that no record would have is listed, and the log itself is never changed, so you decide when to delete it. An entry that is a record already, with the same text, is skipped.

### Before each commit

`loadline init --hook` does what `init` does, and installs a Git hook, so that `git commit` runs `loadline check` first in this clone. If there is a hook already, or a hook manager such as Husky, pre-commit or Lefthook, it installs no hook, and prints what to add to yours.

The hook checks the files on disk, not what is staged. It lets the commit through, with a notice, where Loadline is not installed. Git does not run it for a rebase, or for a merge, cherry-pick or revert without conflicts, and a hook is never cloned with a repository. So let CI run `loadline check` too.

### Context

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
| `--json` | Print one [JSON object](#json) with the same content, within the same limit. |

The exit code is 0 whether or not a record applies, and 2 as for `check`.

### Show and status

`loadline show D-012 B-003` prints records whole, in that order, with what each supersedes, what superseded it, and its `paths`. An ID that no record has is named above the records, with the nearest one, and so is a file that cannot be read as a record. The others are still printed, and the exit code is 1.

`loadline status` shows the state of the repository on one screen: how many records there are of each type and status, the open ones, and the files over or nearest to their limits. It also names records that cannot be used, and counts open and active ones that have no `paths` and that no file in Git's list cites, because `loadline context .` does not find them. Long lists are cut and counted, and `--json` has all of them. The exit code is 0 whatever it finds, because `check` is what fails.

### Errors, warnings and notes

- `error:` fails the check. A file is over its limit, and longer than the [baseline](#files-that-are-too-long-already) allows if it is listed there, or cannot be measured. If a file is over its limit only because it is a link to, or imports, another file that has an error, that error names it instead.
- `warning:` is probably a mistake that somebody can fix. It fails the check only with `--strict`, which suits CI.
- `note:` is only information, such as Markdown files over 25,000 tokens that have no limit, except changelogs and release notes. It never fails the check.

At most ten of each kind are shown, and a line says how many more there are. `--json` has them all.

Loadline reads no file over 10 MiB. A larger text file is an error if it has a limit or an entry file imports it.

| Exit code | Meaning |
| --- | --- |
| 0 | Everything is fine, or there is nothing to check |
| 1 | Errors were found, or warnings with `--strict`, or `show` could not print every ID |
| 2 | Wrong usage, a mistake in `loadline.toml` or `loadline-baseline.toml`, or a failure such as no Git repository |

### JSON

`check`, `context`, `show` and `status` take `--json`, and then print one JSON object, even if they fail. [docs/json.md](https://github.com/LucasHolik/gh-loadline/blob/main/docs/json.md) describes every field. Fields may be added, but none is removed or changes meaning without a new `version` in the object.

## What is coming

The [rough plan](https://github.com/LucasHolik/gh-loadline/blob/main/docs/rough_plan.md) has the next steps, and the [specification](https://github.com/LucasHolik/gh-loadline/blob/main/docs/spec.md) says how it should behave.

## Contributing

[ARCHITECTURE.md](https://github.com/LucasHolik/gh-loadline/blob/main/ARCHITECTURE.md) maps the code. [AGENTS.md](https://github.com/LucasHolik/gh-loadline/blob/main/AGENTS.md) explains how AI agents work on this repository, and has the commands to build and test it.

## Licence

[MIT](https://github.com/LucasHolik/gh-loadline/blob/main/LICENSE)
