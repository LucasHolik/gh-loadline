# Decisions

The starting decisions are in [spec.md](spec.md). This file records what has been decided since, and anything that changes the specification.

## Open

None.

## Closed

### D-001. Condense the agent instructions

- **Context**: AGENTS.md came from a setup template of about 5,000 estimated tokens, and must stay under 4,000 with extra permissions and handover rules added.
- **Choice**: keep every rule that changes what an agent does, merge the overlapping ones, and drop the explanations. Rules about asking the user are replaced by the permissions in section 1 and the short stop list in section 8.
- **Decided by**: overseer, 2026-12-24.

### D-002. Publish a binary only, from a single crate

- **Options**: a library with a thin binary, a workspace, or one binary crate.
- **Choice**: one binary crate with internal modules. A public library would be an interface to keep stable that nobody has asked for. A library target can be added later without breaking anyone.
- **Decided by**: overseer, 2026-12-24.

### D-003. Which YAML parser to use for frontmatter

- **Context**: `serde_yaml` is no longer maintained. Needed at the start of phase 2.
- **Findings, 2026-12-24** (crates.io and the RustSec database): `serde_yml` and `libyml` have advisories (RUSTSEC-2025-0068, RUSTSEC-2025-0067), so they are ruled out, as is `yaml-rust` (RUSTSEC-2024-0320). `serde_norway` and `serde_yaml_ng` are forks with no release since 2024. `saphyr` 0.4.1 (November 2026) and `yaml-rust2` 0.13.2 (November 2026) are active and small. `serde-saphyr` 3.1.0 (December 2026) is active, but much larger and needs Rust 1.89.
- **Options**: one of the active parsers, or a small parser for a documented subset of YAML. The last adds no dependency, but would reject valid YAML that people write by hand.
- **Choice**: neither. See D-026.
- **Decided by**: overseer, 2026-12-24.

### D-004. How to count estimated tokens

- **Context**: the specification says characters divided by 4, rounded up. The same commit must give the same result everywhere, but Git on Windows may check files out with CRLF line endings.
- **Choice**: count Unicode scalar values, count a CRLF pair as one character, and ignore a leading byte order mark. Bytes that are not valid UTF-8 count as one replacement character for each invalid sequence.
- **Decided by**: overseer, 2026-12-24.

### D-005. Use clap for the command line

- **Options**: `clap`, a smaller parser such as `lexopt`, or the standard library.
- **Choice**: `clap` 4 with derive. It is widely used and actively maintained. Its generated help and suggestions for mistyped commands matter, because agents learn the tool from `--help` and from errors. It also exits with 2 on wrong usage, as the specification asks. The cost is about ten small dependencies.
- **Decided by**: overseer, 2026-12-24.

### D-006. Supported Rust version and platforms

- **Choice**: edition 2024, with a declared minimum of Rust 1.88, because `globset`, which phase 1 is expected to need, requires it. CI checks that version as well as stable. Raising it is allowed in any minor release. Loadline targets Linux, macOS and Windows on amd64 and arm64, and CI tests each operating system.
- **Decided by**: overseer, 2026-12-24.

### D-007. Keep CI free of unnecessary actions

- **Choice**: use only `actions/checkout`, pinned to a commit SHA, and the Rust toolchain already on the runners. No cache action, because the build is small and each third-party action is code to trust.
- **Decided by**: overseer, 2026-12-24.

### D-008. Repository URL while the repository is called `loadline`

- **Context**: the specification expects `gh-loadline`, which `gh extension install` needs. The repository is currently called `loadline`.
- **Choice**: use the current URL in package metadata. GitHub redirects old URLs after a rename, so nothing published breaks. Renaming is left to the user, because it affects their existing clones. The README must not offer the gh route until the name is right and binaries exist.
- **Decided by**: overseer, 2026-12-24.

### D-009. Test macOS on Intel runners

- **Context**: GitHub is short of arm64 macOS runners. On 2026-12-24 a `macos-latest` job here waited 15 minutes and was cancelled without starting, and other projects have reported the same since November. A missing runner would block every merge and release.
- **Choice**: run the macOS tests on `macos-26-intel`, a standard runner that is free for public repositories. Loadline has no code that depends on the processor, so this still covers how macOS behaves. Return to `macos-latest` when its queue is reliable.
- **Decided by**: overseer, 2026-12-24.

### D-010. How the crate is published

- **Choice**: `release.yml` runs on every push to main and stops at once unless `Cargo.toml` has a version that crates.io lacks. It uses `CARGO_REGISTRY_TOKEN` while that secret exists, and trusted publishing when it does not, so deleting the secret is the whole switch. Version 0.0.0 is never published.
- **Reason**: trusted publishing needs no stored credential, but only works for a crate that already exists. The package is built in a job without credentials, and published with `--no-verify` in one that has them, so no dependency's build script runs near the token.
- **Decided by**: overseer, 2026-12-24.

### D-011. Use tempfile in tests

- **Choice**: `tempfile`, for tests only. It gives each test its own folder and removes it even when the test fails. The standard library has no safe equivalent.
- **Decided by**: overseer, 2026-12-24.

### D-012. Ignore GIT_DIR unless GIT_WORK_TREE is also set

- **Context**: Git sets `GIT_DIR` when it runs hooks. On its own it makes Git treat the current folder as the top of the working tree, which is wrong in a subfolder.
- **Choice**: remove `GIT_DIR` and `GIT_COMMON_DIR` when `GIT_WORK_TREE` is not set, and let Git find the repository from the current folder. When both are set, someone chose them, so respect them.
- **Decided by**: overseer, 2026-12-24.

### D-013. Rename the repository to `gh-loadline`

- **Context**: completes D-008. `gh extension install` accepts only repositories whose names start with `gh-`.
- **Options**: keep `loadline` and do without the gh route, or rename. The user considered both.
- **Choice**: rename, done on 2026-12-24. The crate and the command stay `loadline`. Cloud sessions cannot change repository settings, so the user does it by hand. GitHub redirects the old address, and a session started under the old name keeps using it.
- **Order**: rename before setting up trusted publishing on crates.io, which is tied to the repository name.
- **Decided by**: the user, 2026-12-24.

### D-014. Which files `check` sees, and tests changed for it

- **Choice**: files that Git tracks, or that are untracked and not ignored. `GIT_INDEX_FILE` is dropped along with `GIT_DIR` (extends D-012), because a hook's temporary index would hide files. An ignored entry file is left out, because it differs between machines.
- **Tests changed**: `a_subfolder_gives_the_same_result` and `no_entry_files_is_fine`, because nested files now count and the message says so. `something_other_than_a_file_is_a_problem` now commits the file before replacing it with a socket, because Git never lists an untracked one. Its assertions are the same.
- **Decided by**: overseer, 2026-12-24.

### D-015. How imports are found and counted

- **Choice**: follow the rules Claude Code documents for `@path` imports. Where its documentation is silent, the paths in a symlinked file are relative to the file it leads to, and `@a.md#heading` means `a.md`. Any imported text file is searched for further imports.
- **Copilot**: `.github/copilot-instructions.md` follows no imports, because Copilot does not document any.
- **Counting**: the total is the sum of the estimates for each file, so it always matches the sizes printed. Each file counts once for each entry file.
- **Notes**: an import that is not counted is named once in the report, under the first entry file that reaches it. A word after `@` that matches no file is a mention unless it ends in `.md`.
- **Tests changed**: `reports_both_entry_files_on_one_line` and `a_file_that_replaced_a_link_is_measured_itself` now expect the imports in the sizes. `a_file_just_over_the_limit_fails` no longer imports the file that is over, so that it still tests one problem.
- **Decided by**: overseer, 2026-12-24.

### D-016. Use pulldown-cmark to read Markdown

- **Options**: `pulldown-cmark`, `comrak`, or a small scanner of our own for code and comments.
- **Choice**: `pulldown-cmark` without default features, which adds two small dependencies. It reports where each element is in the source, so imports are searched for in the original text outside code and comments. A scanner of our own would get nested lists and fences wrong. Phase 2 needs it for links.
- **Decided by**: overseer, 2026-12-24.

### D-017. How limits in `loadline.toml` match files

- **Wildcards**: only `*` and `**`. Braces, brackets and `?` would each need their own rules for precedence, escaping and non-English names, and a second line in the config does the same job. Brackets are ordinary characters, because paths such as `app/[id]/notes.md` are common. Braces and `?` are errors that say what to write instead, so a key never silently matches nothing.
- **Precedence**: an exact path, then a glob that names the file, then a glob that names only folders or part of the name. The first version compared only the number of literal characters, so `"packages/frontend/**"` loosened the limit of an AGENTS.md but `"web/**"` did not. Now neither does.
- **Other choices**: binary files are skipped when only a glob matches them, and counted on the last line. A `loadline.toml` that Git ignores still applies, with a note. Problems never suggest raising a limit.
- **Decided by**: overseer, 2026-12-24.

### D-018. Use toml and globset for the config

- **Choice**: `toml` with only its parser, which gives the line of each mistake without `serde`, and `globset` without default features. Both are widely used and actively maintained. Together they add ten crates to the build.
- **Alternatives**: `toml_edit`, which is larger and only needed to write files, and a glob matcher of our own, which would be small now that there are two wildcards but slower to get right for thousands of files.
- **Decided by**: overseer, 2026-12-24.

### D-019. Which findings are warnings

- **Context**: the specification has warnings, which fail only with `--strict`, but the first ones it lists arrive in phase 2. Until then `--strict` would do nothing.
- **Options**: leave `--strict` to phase 2, ship it doing nothing, or make some of the present notes warnings.
- **Choice**: a warning is probably a mistake that somebody can fix in the repository, such as an import of a missing file, or a limit that applies to nothing. A note is only information, such as an import from the home folder. CI can then use `--strict` to catch a mistyped path, and the word tells an agent whether there is something to do.
- **Tests changed**: those that expected `note:` for a finding that is now a warning change only that word, and the helper `assert_notes` leaves it to its callers. `links_that_lead_nowhere_or_outside_are_named` expects warnings before notes. `four_imports_in_a_row_are_followed_and_a_fifth_is_not` expects one more sentence, which offers backticks as a way out. Three tests and the helper have new names, because they said "note". `a_config_without_limits_keeps_the_defaults` uses a smaller README.md, still over the default limit, so that the new note about large files does not appear.
- **Decided by**: overseer, 2026-12-24.

### D-020. The JSON format

- **Choice**: with `--json`, stdout holds exactly one JSON object whenever the command line was valid, even if the check could not run, so a reader never has to parse prose or an empty answer. The error also goes to stderr, for logs that keep only that. It is an object, like a finding, so that it can gain fields. `version` is raised only if a field or kind is removed or changes meaning. New ones may appear without it.
- **Paths and safety**: paths are exact rather than escaped for reading, so that they can be used. Characters that could alter a terminal are written as JSON `\u` escapes, which changes nothing for a parser. Bytes that are not Unicode become replacement characters.
- **Writing it**: a small writer of our own, because `serde_json` would not escape those characters and the format is only strings, whole numbers, lists and objects. `serde_json` is a dependency of the tests only, as an independent reader.
- **Decided by**: overseer, 2026-12-24.

### D-021. A version belongs to the commit it was published from

- **Context**: a release has three steps that can fail apart: the crate, the tag and the GitHub release. 0.0.1 was published before tags existed, so comparing only version numbers would have tagged a later commit as 0.0.1.
- **Choice**: `cargo publish` records the commit inside the crate. The release workflow reads it from crates.io, and only that commit can be tagged as the version or finish its release. Every other commit with the same version does nothing, and says so. The crate goes first, because it is the step that cannot be undone, and the release appears complete or not at all.
- **Decided by**: overseer, 2026-12-24.

### D-022. How the binaries are built

- **Choice**: static musl on Linux, so that they run on old and minimal distributions. A static C runtime on Windows, so that nothing else has to be installed. macOS 10.12 on Intel and 11.0 on Apple Silicon at the oldest, which are Rust's own limits. The Apple Silicon binary is cross-compiled on Intel (D-009), and its signature is checked.
- **Actions**: extends D-007 with `actions/upload-artifact` and `actions/download-artifact`, from GitHub itself and pinned. Jobs cannot pass files without them.
- **Rehearsal**: pull requests that change how the binaries are built, which includes every version change, run the same jobs as a release, without credentials.
- **Decided by**: overseer, 2026-12-24.

### D-023. Check Apple Silicon and installing outside CI and Release

- **Choice**: `macos-arm64.yml` runs the tests on Apple Silicon, and `after-release.yml` runs every released binary and `gh extension install` on six platforms. Neither can block a merge or hold up a release, because GitHub is short of arm64 macOS runners (D-009). A job that never gets a runner shows as queued or cancelled, never as passed. Session reports say whether these ran.
- **How it starts**: `workflow_run`, because a release made with `GITHUB_TOKEN` starts no other event, and starting it directly would need another permission.

### D-024. The default limits, tested on real repositories

- **Evidence, 2026-12-24**: 248 public repositories with agent files, mostly large and well known, with 1,547 distinct entry files. Half are under 900 tokens with their imports, and a tenth are over 4,000. That is 28% of the repositories, or 18% counting only files at the top. The typical file that is over is far over, at about 6,400.
- **Entry files**: keep 4,000. A higher limit mostly spares files that are plainly too long. Claude Code advises under 200 lines, and files of that length in the sample are about 3,000 tokens.
- **Large Markdown files**: a note from 25,000 tokens, which was the most that Claude Code's reading tool returned at once. The placeholder of 10,000 would have put the note on 84% of passing checks. Changelogs are left out, because they were half of the files named, they are meant to grow, and agents search them rather than read them. With both, small and medium repositories see the note on about a fifth of passing checks.
- **Decided by**: overseer, 2026-12-24.

### D-025. Report a text once, and do not call a personal import a mistake

- **Context**: in the same sample, 77 of 239 errors repeated a text that already had one, because CLAUDE.md is often a symlink to AGENTS.md or only imports it. The advice for those, to put backticks around the import, would have broken them. All four imports reported as missing were files that Git ignores on purpose, such as `CLAUDE.local.md`.
- **Choice**: a file over its limit gets no error of its own if it is a link to, or loads, another file that has an error, its limit is no stricter, and it would be within its limit without that file. The error of the other file names it, and JSON lists both under `files`. Copies of a text get an error each, because each has to be edited. A missing import that Git ignores is a note.
- **Asking Git**: `git check-ignore --no-index`, once for all missing imports. With the index, one path inside a submodule makes Git refuse them all. It runs no program (E-018).
- **Tests changed**: `the_target_is_measured` in `links_checked_out_as_files` expects one error that names the other three files, instead of four. `files_outside_the_repository_are_named_but_not_read` also expects the advice to correct the path. Tests of the note about large files have sizes to match 25,000 tokens (D-024).
- **Decided by**: overseer, 2026-12-24.

### D-026. Read frontmatter with saphyr-parser alone

- **Context**: closes D-003. Loadline needs a flat list of fields, the line of each mistake, and the place of a value so that it can change one without touching the rest.
- **Options**: `saphyr` 0.4.1, `yaml-rust2` 0.13.2, or `saphyr-parser` 0.4.1, the part of `saphyr` that only reports what it reads.
- **Choice**: `saphyr-parser`. Tried on 2026-12-24: it gives the line and the exact place of every value. It leaves values as text, so a title of `2024` or `true` stays as written, while the others turn them into a number and a boolean. Aliases are not expanded, so they cannot fill the memory. 200,000 open brackets were refused in under a millisecond, and 200,000 nested lists took 44. It brings `arraydeque` and `thiserror`, and `saphyr` itself would add several more. It works with Rust 1.85.
- **Take care**: positions count characters, not bytes, even where its own errors say "byte", and a byte order mark is one character. The place of a value includes its tag, and the last new line of a block.
- **Decided by**: overseer, 2026-12-24.

### D-027. What counts as a record, and when `check` looks

- **Context**: many repositories already have a `docs/decisions` folder in another format, and `check` must never start to fail in one that has not asked for more than size limits. But a malformed record must not be skipped in silence either.
- **ID**: the prefix of a type, a hyphen and three or more digits.
- **Record**: a Markdown file in the folder of a type, or below it, that starts with a line `---` and has either a name that starts with an ID or a line `id:` in its frontmatter whose value starts with the prefix and a hyphen. That line is found in the text, before any YAML is read, so a mistake elsewhere cannot hide a record. `id: D-12` is therefore a record with an invalid ID. Files whose names start with `_`, and all others, are left alone.
- **`check`** validates records, citations and links only if `loadline.toml` has a `[records]` table, which may be empty. Without it, `check` gives one note that there are records it does not check, and how to turn that on. This replaces "with a config or records" in the specification. With the table, a file whose name starts with an ID but that has no frontmatter is an error.
- **`context`, `show`, `status` and `new`** need no table.
- **Alternatives**: checking wherever records exist, which could fail a repository whose other tool uses `id: D-001`, or making the errors warnings there, which would give one kind of finding two severities (D-019).
- **Decided by**: overseer, 2026-12-24.

### D-028. How records are validated

- **Unreadable or merely wrong**: a record whose ID, title, status or paths cannot be told is unreadable, and later commands name it instead of using it. One with any other mistake, such as a wrong name or a repeated ID, is an error for `check` but still usable, because leaving it out would hide what it says.
- **One mistake, one finding**: a file copied without a new `id` is reported for its name and not as a duplicate too, and records that an unreadable one may supersede are not reported. While a file has two IDs, or two files share one, loops and statuses that depend on it are not reported either. They appear once that is corrected.
- **Limits on reading**: frontmatter over 64 KiB is an error, which bounds time and memory. No more is searched for an ID. The text of a record is not kept, but read again when a command prints it. Bytes that are not UTF-8 are an error only there. In the body they are replaced, as in other documents.
- **Shapes**: `paths` and `supersedes` may be one text instead of a list, because that cannot mean anything else.
- **Binary records**: skipped if only a glob in `[limits]` matches them, like other files. Without a matching key, the limit for records applies, so that none is passed over in silence.
- **Correction to D-026**: the place that `saphyr-parser` gives for quoted text includes a comment after it. `frontmatter.rs` corrects this.
- **Tests changed**: two in `tests/config.rs` used `records` as an unknown key. One now uses `rules`, and the other expects `[RECORDS]` to suggest `records`.
- **Decided by**: overseer, 2026-12-24.

### D-029. What counts as a citation or a broken link

- **Citation**: an ID as a whole word. A hyphen and a letter may follow, because `docs/decisions/D-012-keep.md` in a comment does cite D-012, but not a hyphen and a digit, as in `B-737-800`. Code in Markdown does not count, nor does any word in backticks.
- **IDs that no record has**: not reported in the text of a link that has the same ID in its destination, in a destination, or in a web address. The first two would repeat a broken link, and the last means another project.
- **Two kinds** for a missing record, `citation-missing-in-document` (error) and `citation-missing-elsewhere` (warning), because a kind has one severity (D-019).
- **Links go by what Git lists**, not by the disk, so that every platform agrees. A file that Git ignores is missing for everyone else, so a link to it is broken. Files that a sparse checkout left out exist. Links into submodules and nested repositories are not checked, and neither are templates (`_*.md` in the folder of a type).
- **Superseded with no known replacement**: no warning, because the record already has an error.
- **Shared patterns**: limits and records use one module, so a key in `[limits]` over 4,096 bytes is now an error, and the advice about a slash at the end no longer mentions limits.
- **Tests changed**: `records_of_every_type_can_pass` and `five_thousand_records_are_checked_quickly` gained the files that their patterns name, because a pattern that matches nothing is now an error.
- **Decided by**: overseer, 2026-12-24.

### D-030. What `context` prints

- **The promise**: everything on stdout, in text and in JSON, is within `--limit`. The lowest is 500 tokens, because less has no room for a record and the notes. Records are printed whole or listed, never cut. Notes get at most half the room, and the list of records that did not fit keeps an eighth, but never at the cost of the best record. Each list that is cut says how much is missing.
- **Bodies are indented by two spaces**, and no other line is, so that the text of a record cannot pass for Loadline's own.
- **Records with mistakes**: used as usual if they can be. One that cannot be read, or has a pattern that is not valid, is named first with its problem, because without a `[records]` table `check` would not explain it. This replaces the advice to run `check`.
- **A pattern that names a folder** counts for everything in it, although `check` calls it an error, because leaving the record out would be worse.
- **Retired records** are only counted, unless `--all` is given. A cited one that was superseded leads to its replacement, or to a line that says it is not known and which files it may be.
- **No confident "none"**: when the repository has no records, the output says where it looked. It also counts files that may be records but were left out by a sparse checkout. A file whose name has an ID but that has no frontmatter is named if something cites the ID, and always if it starts with a merge conflict.
- **The advised limit** is one at which every record is printed whole, by laying the output out again. Lists of notes may still be cut there.
- **`status` is `passed`** in JSON whenever the command could run, so that `error` means the same for every command.
- **Decided by**: overseer, 2026-12-24.

### D-031. How changed files are found

- **Filters**: switched off with `--config-env=filter.<name>.<key>=<empty variable>` for each one that `git config` lists. The plan said `GIT_CONFIG_COUNT`, but `GIT_CONFIG_PARAMETERS`, which Git sets for `git -c`, beats it, and then a filter ran. This beats both. Only `git diff-files` compares contents. The other commands read objects, refs or the index. Tried with about 50 hostile repositories on Git 2.43 and 2.56.
- **The default branch**: the `HEAD` of `origin` or `upstream`, or else `main`, `master` or `trunk` there, then the first other remote, then local branches. If both remotes have one, the nearest shared commit counts. The local one comes last, because commits that are not pushed yet are changes too.
- **Never silently less**: if something cannot be compared, a sentence says what. Without a shared commit, as in a shallow clone, it compares with the tip of the default branch, which lists too much rather than too little.
- **Forks**: if the nearest shared commit is not in the other remote's branch, a sentence says so, unless only `origin` lags behind `upstream`, where nothing is missed.
- **Submodules and nested repositories** on disk are named in one sentence, because nothing in them is compared.
- **`GIT_ADVICE=0`** for every Git command, because hints in several lines looked like warnings.
- **Decided by**: overseer, 2026-12-24.

### D-032. What `show` and `status` print

- **`show`**: problems come first, above the records, so that a long record cannot push them out of sight. An ID in another letter case is accepted if only one can be meant. Any other mistake, such as `D-12` for `D-012`, is answered with "Did you mean", because showing a record that was not asked for could mislead. No limit, because whoever names a record wants all of it.
- **`failed`** is the status in the JSON of `show` with exit code 1, as for `check`.
- **`status`** exits with 0 whatever it finds, because `check` is what fails. Its text stays on one screen, and `--json` has everything. It finds the records that `context .` does not find with the search of `context` itself, so that the two cannot disagree. A record with a pattern that is not valid is named as one that cannot be used, but still counted, because its status is known.
- **B-003**: a replacement that is known is named next to the one that is only possible, in the entry of the record. At most three of each are named, and other known ones counted, because a list for each record grew with the cube of their number: a hostile repository of 2 MB took 1 GB.
- **The JSON reference** moves from the README to `docs/json.md`, because it had become longer than the rest of what a newcomer reads.
- **Decided by**: overseer, 2026-12-24.

### D-033. How Loadline writes

- **One place**: `Repo::write` takes a list of changes, and makes all of them or none. It never overwrites a file that is new or has changed, and never writes through a symlink, out of the repository, into `.git` or into another repository. If undoing fails too, the error names whatever is left.
- **Reading back**: text is read with the project's own reader before it is written, and refused if it would not say the same. A block of YAML with a comment is refused, because replacing it would lose the comment.
- **`check` after writing**: both commands open the repository again, and report what `check` finds that it did not find before. So "it passes, unless the command said otherwise" does not depend on foreseeing every case.
- **Output**: only the path on stdout of `new`, everything else on stderr. If stdout cannot be written, the error says that the change was made, so that nobody makes it twice. No `--json`, which can be added when somebody needs it.
- **No lock**: two runs at once can take one ID. Every run but the first to finish says so, and `renumber` settles it.
- **`--supersedes`** takes over the `paths` of the old record unless some are given. Otherwise `context` would no longer find the rule, and nothing would say so. `new` refuses to supersede a record that has been superseded, and names what replaced it.
- **Decided by**: overseer, 2026-12-25.

### D-034. How the next ID is chosen

- **Choice**: one above the highest ID of that type in records and file names, here and in every local and remote-tracking branch, and in what Markdown files here mention. The last is for logs that have not been imported (E-082), whose headings may have the ID in backticks, so code counts in headings. Other code does not.
- **Not counted**: a mention with more than six digits, such as `D-20261224`, and IDs that only other files mention, such as `E-404` in code, which are passed over. If a mention decides the number, the output says where it is.
- **Branches**: only names of files, from Git's objects, so nothing is compared and no program runs. In a partial clone nothing is fetched. A branch that cannot be read, is over 50 folders deep or has a listing over 10 MiB is named.
- **`renumber`** refuses if no other record has the ID, because every citation would then lead nowhere. It lists mentions and changes none, because each may mean either record.
- **Decided by**: overseer, 2026-12-25.

### D-035. Edge cases can be `accepted`

- **Context**: this repository's own logs, converted into 142 records in a temporary copy. Of 108 edge cases, 38 were not handled, and 34 of those say "low priority" or "no plan to". As `open`, they would fill `status` for ever, and `context` would print them before the decisions that a file cites.
- **Choice**: a second active status, `accepted`, for one that is known and will stay as it is. With it, 4 were open. The order of `context` and its limit of 4,000 tokens stay: a source file of this repository had up to 36 records, all of which fitted in 4,500, and those cut were listed by title.
- **Also seen**: IDs that are only examples in this project's own unit tests count as citations (E-124).
- **Decided by**: overseer, 2026-12-25.

### D-036. Release notes are a file for each version

- **Choice**: `docs/releases/v<version>.md`, in the same PR as the version, so notes of an older version can never be released by mistake. The release job reads the file from the released commit through GitHub's API, so a re-run days later has the same text, and that job still runs no code from the repository.
- **A script** checks what the commit holds, not the disk: a real file, in UTF-8, not blank, and at most 125,000 bytes, because GitHub refuses more, and would do so only after the crate is published. `ci.yml` runs it on every PR with a new version, and `release.yml` before anything is built.
- **GitHub's own list** of pull requests is dropped, because internal titles do not help users. The notes link to the comparison of the two versions.
- **Decided by**: overseer, 2026-12-25.

### D-037. The JSON that becomes public with 0.2.0

- **Choice**: the fields and kinds in `docs/json.md` as they are, under the rule of D-020. One name has one meaning in every command: `replaced_by` is always the end of the chain, and known replacements next to one that is not known are `also_replaced_by`.
- **`new` and `renumber`** have none (D-033). What `new` prints on stdout, one path, is meant to stay the same.
- **Decided by**: overseer, 2026-12-25.

### D-038. How the baseline works

- **Growth**: a file fails only if it is larger than its entry. Up to 250 tokens of the frontmatter of a record do not count towards that, because the first useful thing to do with a long record that was imported is to add `paths`, and superseding one changes its status. Neither should fail the check. That is room for both, but not without end: frontmatter has no limit of its own, and text between two horizontal rules looks like it, so all of it would let a file grow unseen. The price is that the text of a record may grow by what its frontmatter was, up to 250 tokens, once. The alternatives were some slack in each number, which entry files and records without frontmatter would get too, and letting commands raise an entry, which would end the promise that none does. Entry files have no such allowance, because agents load all of them.
- **One file, edited in place**: `loadline baseline` changes only numbers and lines that go, so comments, order and line endings stay. It clamps every number and reads the text back before it writes. An entry whose size is not known now, for example because an import cannot be read, a sparse checkout left it out or it is in a submodule and not here, stays as it is.
- **Kinds**: a file that has outgrown its entry is `file-over-baseline`, a new kind, because `file-over-limit` already has a meaning (D-020). Entries that are not needed, or whose file is gone, are warnings, because somebody can fix them.
- **An entry no greater than the limit** has no effect, so the file gets the usual error.
- **A mistake in the file** stops every command with exit code 2, as one in `loadline.toml` does. Ignoring it would report files as too long that are not to blame.
- **Other checks leave the file alone**: IDs in its paths are not citations, or every long record would count as cited, and only a key with its exact name in `[limits]` gives it a limit.
- **Decided by**: overseer, 2026-12-25.

### D-039. How a log becomes records

- **Principle**: a wrong status, title or date that looks right is worse than none, so nothing is guessed, and what is not understood is listed with its lines and the reason. Every line of the log is in one record, or in the list of what none has.
- **Entry**: a heading or a list item that starts with an ID of a known type, after a box to tick if there is one. A heading's entry ends at the next entry, or at a heading that is no deeper. An item's ends where Markdown ends the item. Something else before the ID, such as an emoji, makes it no entry, and it is listed. Each such ID is named once, where it is most like an entry, so that an index above does not hide it. If an ID has a heading, items that start with it only mention it, as in a table of contents.
- **Title**: loses one full stop or colon at its end. If it cannot hold what the line says, because of a link, a ticked box or more than 200 characters, the record's text starts with the whole original.
- **Text**: the bytes of the log. Only the indent of a list item is removed, by columns, because it would turn text into code.
- **Status**: the nearest heading above that is a status of the type. Parents count, so that `## Open` with `### Storage` below it gives `open`. The price is that `## Accepted` with `### Deprecated` below it gives `accepted`. `Closed` gives `accepted` or `fixed`, but only directly above the entry and only for decisions and bugs, because it does not say how something was closed.
- **Date**: only from a line with a label such as `Date` or `Decided by`, with nothing after the date, or from a first line that is only a date, and only if no other line has one. Lines in code, HTML and nested items do not count. `Date due` or `Found in: 1.2 (2024-01-01)` is not the date of the record.
- **No entries**: exit code 2, as for `renumber` with a file that is not a record, because nothing that was asked can be done.
- **Decided by**: overseer, 2026-12-25.

### D-040. How `import --write` works

- **Text**: the bytes of the log, mixed line endings included, apart from the indent of list items (D-039) and links. Relative links, images and definitions are rewritten so that they lead where they led before, and read back with the same parser. If they would not read the same, the text stays as it is and the output says so. A definition such as `[a]: b.md` elsewhere in the log is copied to the entries that use it, up to 50 MB in all, because without it the link would silently become plain text. Links in HTML and footnotes defined elsewhere are only listed.
- **Links to the log**: one to the heading of an entry leads to its record. Others still lead to the log, and are listed, because they break when it goes.
- **Imported before**: an entry counts as that if exactly one file has its ID, with the text that import would write there, whatever its fields say, because adding `paths` is what a person should do next. Any other text is a clash, and nothing is written.
- **The log is never changed.** The output says when to delete it, and what would then be only in Git's history, so nothing in it may go unnamed. Only its title, headings that are the name of a status, rules and blank lines are not named.
- **Baseline**: only for records that this run created and that are over their limit, and only if the file exists. An entry that is there already stays as it is. The baseline is written after one record that needs no entry, and before all others. So a run that is killed leaves no long record without its entry, and the first record keeps a second run from touching the baseline.
- **Text that `---` makes a heading**: a line that starts with an ID, or is the name of a status, with `---` directly below it, would become a false entry, or change the status of all that follow. If the other entries, or the other sections with a status, are written with `#` or as items, nothing is written until it is settled, because either way out is quick and a false record is hard to notice. A log that underlines all of them is left alone.
- **What to do next** is a numbered list that ends with a passing `check`. For that, a third `check` runs as if the `[records]` table were there already.
- **Syncing** (changes D-033): only a file that takes the place of another, as in `renumber` and `new --supersedes`, waits until the disk has it. Syncing each new file made the tests with thousands of records run for over 20 minutes on macOS, where it empties the cache of the drive. The price is that a new record may be empty after a power cut, and that some network file systems may report a full disk too late. What the record was made from is still there.
- **Test changed**: the help of `import` was tested not to promise `--write`, and is now tested to explain it.
- **Decided by**: overseer, 2026-12-25.

### D-041. When a file is offered as the new name of one that is gone

- **Context**: a file in the baseline that was renamed often grows a little too, because its links become longer. It was then not named, and the advice was to remove the entry, which costs its number (E-127). But a wrong name would move the entry of one file to another.
- **Choice**: a file is offered on the first of these grounds that holds, if no other entry could mean it just as well, and none is offered twice. "About the same size" is at most 5% more or less than the entry.
  1. It is the only one of about the same size that has the same name, the same title for a record that was renumbered, or the same ID of a record, in that order. The title comes first because two records with one ID are what `loadline renumber` is for. For names, the last three and then the last two parts of the path are compared before the last alone, and exactly the same size comes before about the same.
  2. It is the only one left with the same name or ID, and is no larger than the entry. This comes before the third because files get shorter while their entries stay, and one may then have the size that another had.
  3. It is the only one of about the same size with the same extension.
  4. It is the only one left with the same name or ID, whatever its size.
- **Tried** on 16,000 random repositories: 17,224 right offers and 537 wrong ones. With the fourth ground earlier, a file that Loadline itself had renumbered lost to an unrelated one with its old ID. Without the second, there were 553 wrong ones, but fewer where no file had shrunk. The wording always starts with "If", because only a person can know.
- **Never offered**: an entry file for another kind of file or the reverse, because they are measured differently, and a record on size alone. Nothing is offered for an entry that is no greater than the limit of the new file, because it would allow it nothing.
- **The error** for the new file names the line of the old entry, because the text shows only ten warnings.
- **Test changed**: `no_file_is_named_for_two_entries` expected a file with another name and 5,500 tokens to be offered for an entry of 9,000. That is a weak ground now, so the entry in the test is 5,600. Its other entry then gets nothing because of its size, so a new test covers that no file is named for two entries.
- **Decided by**: overseer, 2026-12-25.

### D-042. Paths through an alias of Git

- **Context**: Git runs an alias such as `!gh loadline` from the top, and puts the folder where the person was in `GIT_PREFIX` (E-103). Hooks, `rebase -x`, `bisect run` and editors get the variable too, where paths lead from the top.
- **Choice**: it counts only if the current folder is the top, it is the plain path of a folder in the repository, and no variable shows that a hook of a commit or merge, or a rebase that is not interactive, is running. The others cannot be told from an alias: hooks such as `pre-push`, `post-checkout` and `pre-rebase`, `bisect run`, and `rebase -i -x`. So if nothing is at the path in that folder, but something is there from the top, the top counts, and `context` says so. An error about a missing file says from which folder the path was looked up.
- **Price**: in those, started from a subfolder, a path that exists in both places means the one in the subfolder.
- **Decided by**: overseer, 2026-12-25.

### D-043. What `init` writes, and the one way in which an entry is raised

- **One view**: `Repo::with` gives the repository as it will be, with files that are not written yet. `check`, the baseline, the choice about `[records]` and `--dry-run` all work on it unchanged, so the report cannot differ from what is done. Then everything is written, or nothing. The baseline comes first, so that the next run can complete one that was killed.
- **Exception to D-038**: once there is a baseline, `init` adds or raises an entry only for what it wrote itself, which is the block in AGENTS.md, and an AGENTS.md or CLAUDE.md that it created. A file gets room only if it was allowed its size before this run and is not after it, and then exactly its new size. A new CLAUDE.md gets what AGENTS.md may have plus its own line, and not what AGENTS.md is over that. So one that had an error keeps it, and the output says so. Without this, a new version of the block would break the check of everybody whose AGENTS.md is in the baseline. There are two prices, and the change to the baseline shows both in review. Somebody who deletes the block, fills its place and runs `init` again gains its size, about 220 tokens, each time. And if AGENTS.md has an entry, somebody who removes CLAUDE.md from Git and runs `init` gets a CLAUDE.md with as much room as AGENTS.md, whatever is then written in it.
- **The `[records]` table** is written only in a new `loadline.toml`, and only if `check` would then find no error apart from length, and no document cites an ID that no record has. Otherwise the output has the reason, what to do first and the table to add.
- **No CLAUDE.md if another AGENTS.md has none beside it**: Claude Code reads AGENTS.md itself from version 2.1.277, but only where no CLAUDE.md, `.claude/CLAUDE.md` or CLAUDE.local.md is in the folder or above it (its documentation, 2026-12-25). A new one at the top would stop it reading the others. In a repository with only one AGENTS.md, CLAUDE.md is created, because it works in every version. If somebody's CLAUDE.local.md is all that is in the way, the output says so, because it affects only them. A file that Git does not track never decides what is written for everybody.
- **Refused, with nothing changed**: a mark of the block that is missing, doubled or in code, a file that ends in open code or an open comment, and one of the four files that was deleted but is still tracked, was left out by a sparse checkout, or has other upper and lower case letters.
- **`import` leads to `init`** (changes D-040): without a `[records]` table, its steps end with "Run `loadline init`", and of the two only `init` names the table, the errors that come before it, and a baseline. Before, `import` ran a third `check` and printed the table and the lines for a baseline by hand. Then the two commands contradicted each other: both had people add the table, one said to shorten a file that the other accepted, and a baseline written by hand kept `init` from accepting the files that are too long already. If there are logs, the steps of `init` stop at importing them, which leads back to `init`, because more can only be said truly after that.
- **Logs are found by their entries**: every document with an ID that no record has is tried as a log, so one is named even if its IDs are cited elsewhere first.
- **Tests changed**: in `tests/import_write.rs`, those that expected lines for a baseline, a new `loadline.toml` or the table from `import`: `a_file_with_only_a_version_is_enough`, `without_a_file_init_is_named` (renamed), `import_and_init_can_be_run_in_either_order`, `following_every_step_makes_check_pass`, `a_config_without_the_table_gets_only_a_line`, and `the_logs_of_this_repository_become_records`, which would have checked nothing. All still follow the printed steps to a passing `check`.
- **Decided by**: overseer, 2026-12-25.

### D-045. What `import` and `init` say about logs as people really keep them

- **Context**: a trial on 61 public repositories, 32 of them with logs. No text was lost, but `--status` could hide what an entry says about itself, and most logs have other prefixes than `D` and `B`, which `init` did not mention and `import` explained wrongly.
- **An entry's own status**: a line of its own such as `Status: Superseded` counts before headings and `--status`, under the rules for a date (D-039), with nothing but the value and at most ✅ or ✔, and brackets with only a number or a date. A value that is no status of the type gives none. `Closed` is named but not read, because it says different things of a bug and a decision.
- **Few forms are read, and what looks like another status is quoted.** The first attempt had a reader for each of a line, a title and a mention, and reviews found dozens of forms that they missed. More forms would not end that, so the rule is short, and the output promises no more than it does. Quoted is what does not agree with the status that the entry gets, outside code and comments:
  - a title that has a word for a status anywhere, and what stands beside the title of a list item, if it begins with one, or with a bracket
  - a line that begins with such a word, also after "not", "still" or "partly", if it has a capital, is the first text or is the whole line. "Decided by" and "Decided on" are no status
  - "status" with such a word near it. After the label `Status:`, a value agrees only if nothing but a date, a number, brackets or "by" follows, whatever the brackets say
  - "superseded", or such a word in capitals, anywhere
- **What it leaves out on purpose**: a plain sentence such as "This was later reverted", and other languages. In the trial about half of what is quoted means nothing, most of it in one log that lists "Rejected" alternatives. A look at such a line costs less than a wrong status that nobody sees, but quoting every sentence with "open" or "fixed" would bury the ones that matter.
- **Which log comes first**: an ID belongs to the document with the most text for it, so that an index of titles is not imported in place of the log.
- **Headings**: a status with at most one general noun, and brackets with only a number or a date, such as `## Fixed bugs (2026)`. "Questions" is not such a noun: `## Open questions` is no list of open decisions. Other headings are quoted.
- **Other prefixes**: the refusal prints a type that fits, and each is tried with the real `import` before it is offered. `BUG`, `DEFECT`, `ISSUE` and `KI` change the prefix of `bug`, and `DEC`, `DR` and `DL` that of `decision`, unless the repository uses `B-` or `D-` already. `ADR` gets a type of its own, as in the README.
- **What `init` names**: strictly, because a wrong hint in somebody's first minute costs more than a missing one. A log needs three or more headings with IDs that fill half the file, a prefix or file name that is known, low numbers, and no ID that another such log has too. At most ten prefixes are tried. Read by hand in the trial, all 16 files that it names are logs. It leaves out some real ones. Without a `[records]` table it only names the log, because a new type would switch the check of records on too early.
- **After an import**, the steps name other logs that have the missing IDs, errors that were there before, a `.gitignore` that hides the records, and that records without `paths` are found only where their ID is cited.
- **Tests changed**: those that quote the messages: in `tests/import.rs` `an_entry_without_a_status_is_listed_until_one_is_given`, `an_underlined_heading_of_the_log_is_no_text`, `text_that_markdown_reads_as_a_heading_is_named` and `what_looks_like_an_entry_comes_before_the_other_lines`, and in `tests/import_write.rs` the last step in `every_entry_becomes_a_file_with_its_text`.
- **Decided by**: overseer, 2026-12-26

### D-044. The hook of `init --hook`

- **Exception to D-033**: `Repo::create_pre_commit_hook` is the only code that writes into Git's folder. It takes a text and nothing else, and creates the file `pre-commit`, which must not exist, in the hooks folder of this repository. `Repo::write` still refuses. Nothing is written if `core.hooksPath` is set or the folder is a symlink, because it is then somebody else's, or shared by many repositories. The hook is created only if the folder is `hooks` in this repository's Git folder, whatever any command of Git says.
- **Never next to a hook manager**: Husky 9 ignores a hook in `.git/hooks`, Lefthook renames it and does not run it, and simple-git-hooks overwrites or deletes it. So the files of nine managers are looked for, whether or not they are installed in this clone. For Husky, Lefthook, simple-git-hooks and pre-commit, with prek, the output has the lines to add, which were tried with the managers. For a config of Husky 4 it adds what that version needs. For the others it only names the file, because lines for each would cost more to keep right than they save. The output says that the check runs already only if a script that serves nothing but this hook has it, in the folder that Git uses. A mention in a file such as `package.json` may be for something else.
- **The files on disk are checked, not what is staged** (closes E-019). Reading the index would be a second way to measure everything, for the rare commit of half a file. The hook says so when it stops a commit. Some managers put unstaged changes away first, and then it is what is committed that is checked.
- **Without Loadline** the commit goes through with a notice. `gh extension list` tells whether the extension is there. The exit code of `gh loadline --version` does not: it is 1 without the extension, and also for one that cannot start. It gets a token that means nothing, `GH_TOKEN=none`, because gh refuses to list extensions for whoever is not signed in (tried with 2.4, 2.23, 2.45 and 2.89).
- **No `cd`** in the script, so that `git --work-tree` works (E-035). It sets `GIT_WORK_TREE` only where there is no `.git` at the top, as with `git --git-dir`.
- **A Loadline that crashes or cannot start** stops the commit, and the hook says that Loadline itself failed. A person can commit with `--no-verify`, but nothing goes unchecked in silence.
- **If the hook cannot be created**, the rest of the setup stays, and the exit code is 2.
- **Decided by**: overseer, 2026-12-26.
