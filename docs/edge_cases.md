# Edge cases

Entries that are not handled say in which phase that is expected, if any.

## Reading files

- **E-001. CRLF line endings and byte order marks.** The estimate matches the same file with LF endings and no mark (D-004). Handled: `line_endings_and_a_byte_order_mark_do_not_change_the_estimate`.
- **E-002. Files that are not valid UTF-8, or are binary.** Never a crash. An entry file is still estimated: `a_binary_entry_file_is_still_estimated`. Other binary files are skipped, noted or ignored (E-028, E-042), and bytes that are not Unicode are replaced in JSON: `bytes_that_are_not_unicode_are_replaced`. Handled.
- **E-003. Very large files.** At most 10 MiB of a file is ever read, and imports are searched one file at a time. A larger text file is an error if it has a limit or is imported, because its size is unknown. Handled: the tests in `files_too_large_to_read` and `the_largest_size_allowed_is_read`.
- **E-004. A symlink that leads out of the repository.** Never followed. It is reported rather than silently skipped. A link to a folder inside the repository is ignored, like a real folder. Handled: `a_link_out_of_the_repository_is_not_followed`, `checks_symlinks_in_every_part_of_a_path`.
- **E-005. AGENTS.md and CLAUDE.md that are symlinks to each other.** Common in practice. Both are reported, and the target is inside the repository, so it is read. Handled: `a_link_to_the_other_entry_file_is_read`.
- **E-006. Terminal control characters in file names or content.** Stripped or escaped before printing, so a repository cannot alter the terminal. Handled: `messages_from_git_are_kept_but_made_safe_to_print`, `printable_escapes_control_characters`. New output must go through `text::printable`.
- **E-007. File names with spaces, quotes, newlines or non-English characters.** Shown correctly. Git output is read with `-z`, so Git's own quoting never appears. Handled: `file_names_may_have_spaces_quotes_and_non_english_characters`, `file_names_may_be_any_bytes`, `file_names_cannot_break_the_report`.
- **E-008. Symlinks on Windows without symlink support.** Git checks them out as small text files holding the target path, so the estimate is far too low. The index still records them as links (mode 120000). The link is followed under the usual rules, and Git's own copy settles whether a file that leads nowhere is a broken link or replaced text. Handled: the tests in `links_checked_out_as_files`.
- **E-009. UTF-16 files.** Overestimated, at about double for English text. Agents are unlikely to read them properly either. Not handled, no plan to.
- **E-065. Invisible characters that are not about direction, such as a zero-width space.** Printed as they are. They cannot alter a terminal, but can disguise a name. Not handled, low priority.
- **E-066. A very large Markdown file without a limit that cannot be read.** Left out of the note about large files without a word. Not handled, low priority.

## Repositories

- **E-010. Running from a subfolder.** The same result as from the top. Handled: `a_subfolder_gives_the_same_result`.
- **E-011. Running outside a repository, or without Git installed.** A clear error and exit code 2. Handled: `outside_a_repository_is_an_error`, `a_missing_git_is_an_error`.
- **E-012. A repository with no commits.** Works on the files present. Handled: every test repository without commits, such as `reports_both_entry_files_on_one_line`.
- **E-013. A bare repository.** A clear error and exit code 2. Handled: `a_repository_without_a_working_tree_is_an_error`.
- **E-014. Worktrees, submodules and shallow clones.** `check` covers the worktree it runs in, and does not descend into submodules, which are separate repositories. Handled: `a_linked_worktree_is_checked_instead_of_the_main_one`, `a_submodule_is_checked_separately_from_its_parent`, `an_untracked_nested_repository_is_left_out`, `a_shallow_clone_is_checked`.
- **E-015. Files deleted from disk but still in the index.** Ignored. Handled: `a_tracked_file_that_was_deleted_is_ignored`.
- **E-016. Untracked files.** Included unless ignored by Git, because agents load them too. Handled: `only_untracked_files_can_be_ignored`.
- **E-017. No entry files at all.** Says so and exits 0. Handled: `no_entry_files_is_fine`.
- **E-018. Git running a program named in the repository's own config.** `core.fsmonitor` can name one, and in a partial clone, fetching a missing object can run one, or a hook. All of this is switched off for every Git command. Handled: the tests in `programs_named_in_the_config`.
- **E-019. Running inside a Git hook, where GIT_DIR is set.** The same result as outside one (D-012). Handled: `git_dir_from_a_hook_does_not_change_the_result`. The files on disk are measured, not the staged content. The hook keeps it so (D-044), and CI checks what was committed: `the_files_on_disk_count_and_not_what_is_staged`.
- **E-030. Git changing the wording of its errors.** Only `not a git repository (or any` is relied on, checked with Git 2.43, 2.55 and 2.56. If it changes, users still see Git's own message and exit code 2. Handled: `outside_a_repository_is_an_error`.
- **E-031. Untracked files in a folder that cannot be read.** Git leaves them out with only a warning. Whatever Git prints while it succeeds is passed on as a note, without relying on its words. Handled: `a_folder_that_cannot_be_read_is_noted`, `an_ignore_file_that_cannot_be_read_is_noted`.
- **E-032. A path through a folder link that Windows checked out as a file.** Reported as broken rather than followed. Not handled, low priority.
- **E-033. An untracked pipe or socket named like an entry file.** Git never lists one, so it is ignored. A tracked one is a problem: `something_other_than_a_file_is_a_problem`.
- **E-034. A partial clone that lacks a `.gitignore` object.** Older Git stops, giving exit code 2. Newer Git (2.55) treats the file as absent and says nothing, so an entry file that it would have re-included can be missed. Fetching it would break E-018. It happens in a sparse checkout without cone mode that leaves out the `.gitignore` at the top. Not handled, low priority.
- **E-035. A hook run by `git --work-tree=... commit`.** Git passes `GIT_WORK_TREE=.`, so a hook that changes folder checks only that folder. The hook of `init --hook` does not. Handled for that one: `a_working_tree_given_to_git_is_the_one_that_is_checked`.
- **E-036. Symlinks to network paths on Windows.** Refused, but only after Windows has resolved them, so the server may be contacted. From reading the code, not tested. Not handled, low priority.
- **E-037. A path in the index whose letter case differs from the disk on Windows.** A link checked out as a file could be missed and underestimated. From reading the code, not tested. Not handled, low priority.
- **E-048. Hundreds of thousands of findings.** Memory grows with their number, to about 1 GB for 700,000 with `--json`. Not handled, low priority.
- **E-049. A user who sets `GIT_TRACE`.** Git prints its trace where it prints warnings, so each line may become a note. Not handled, low priority.
- **E-069. Hundreds of entry files that all import each other.** Time grows faster than their number: 3 seconds for 700 and 10 for 1,000. Not handled, low priority.

## Imports

- **E-020. An import loop.** Each file is counted once, and the loop ends. Handled: `a_loop_ends_and_counts_each_file_once`.
- **E-021. Imports nested deeper than agents follow.** Claude Code stops after four hops. Files beyond that are not counted, and the output says so. Handled: `four_imports_in_a_row_are_followed_and_a_fifth_is_not`, `the_shortest_route_to_a_file_counts`.
- **E-022. `@` inside code spans, code blocks and HTML comments.** Not an import. Handled: `code_and_comments_are_not_searched`.
- **E-023. `@name` mentions, email addresses and package names such as `@scope/name`.** Not reported as broken imports. Neither are globs and placeholders, such as `@src/**/*.md` or `@<name>.md`. Handled: `mentions_are_not_broken_imports`, `globs_placeholders_and_aliases_are_not_broken_imports`.
- **E-024. Imports from the home folder or outside the repository.** Never read. Named in the output as not counted. Absolute paths are named only when they end in `.md`, because `@/components/x` is a common alias in code. Paths in the home folder are named when they end in `.md` or start with `@~/.`. Handled: `files_outside_the_repository_are_named_but_not_read`.
- **E-025. Escaped spaces in an import path, such as `@docs/My\ Notes.md`.** Followed. Handled: `a_path_may_have_escaped_spaces_and_non_english_characters`.
- **E-026. HTML comments that Claude Code removes before loading.** Their text still counts, so a file with long comments is overestimated. Imports inside them do not count. Not handled, low priority.
- **E-027. An import with a heading, such as `@docs/rules.md#style`.** The whole file is counted. Handled: tested in `src/imports.rs`.
- **E-028. A binary import.** Named, and not counted. Handled: `a_binary_file_is_not_counted`.
- **E-029. Missing imports in very deep folders.** Explained in about the same time as any other. Handled: `missing_files_in_deep_folders_are_explained_quickly`.
- **E-038. A comment opened inside another HTML block, followed by a blank line.** Markdown ends the block there, so an import after it counts. Not handled, low priority.
- **E-039. Thousands of findings.** The text shows ten of each kind and counts the rest, and JSON has them all. Handled: `the_text_shows_ten_findings_of_each_kind`, `no_finding_is_left_out`.

## Config

- **E-040. A broad glob that also matches an entry file.** It never loosens the default, because a key that names the file is more specific. Handled: `defaults_follow_the_same_rule`.
- **E-041. Brackets in a path, such as `app/[id]/notes.md`.** Ordinary characters. Handled: `brackets_are_ordinary_characters`.
- **E-042. A binary file matched by a glob.** Skipped, and counted on the last line. Handled: `binary_files_are_skipped_unless_a_key_names_them`.
- **E-043. A config that Git ignores.** Applies, with a warning that other machines will not have it. Handled: `a_config_that_git_ignores_applies_with_a_warning`.
- **E-044. `Loadline.toml` or another spelling, or a `loadline.toml` in a subfolder.** Ignored without a word. Not handled, low priority.
- **E-045. A key that matches no file.** Named in a warning, so that a limit never applies to nothing silently. Handled: `a_key_that_matches_no_file_is_a_warning`.
- **E-046. Accented names in decomposed form, as some macOS tools write them.** They do not match a key typed in composed form. The key gets the warning of E-045, which does not say why. Not handled, low priority.
- **E-047. UTF-16 text matched only by a glob.** Skipped as binary, and counted on the last line. Not handled, no plan to (see E-009).

## Baseline

- **E-127. A file in the baseline that was renamed.** The new path is an error, because it has no entry, and the old entry is a warning that names the new path. Changing the path by hand keeps the number. Handled: `a_renamed_file_is_named_next_to_its_old_entry`, `the_files_of_a_renamed_folder_are_each_named_once`. One that also grew is named too, if the grounds are strong enough (D-041): `a_renamed_file_that_grew_is_named_and_can_be_put_right`, `a_file_with_another_name_is_named_only_if_its_size_is_nearly_the_same`. A file that was deleted, next to an unrelated new one with the same name, is offered as well, so the message says "If". So is the other record with the old ID, if one without a title in its name, such as `D-007.md`, was renumbered, or one whose size differs from its entry by over 5%. Not handled, low priority: `renumber` could move the entry itself, because it knows both paths.
- **E-128. An entry whose file cannot be measured now**, because it or an import cannot be read, is too large, is ignored and not here, or was left out by a sparse checkout. The entry stays, and `loadline baseline` says so. Handled: the tests in `unknown_sizes`.
- **E-129. Files in the baseline that load each other.** Each has an entry. One text still gets one error (D-025). Handled: the tests in `imports` of `tests/baseline.rs`.
- **E-130. Records over their limit without a `[records]` table.** `check` says nothing about their entries, and `loadline baseline` keeps them. Handled: `without_a_table_they_keep_the_entries_that_they_will_need`.
- **E-131. `paths` or a status that change in a record at its entry.** Does not count as growth, up to 250 tokens of frontmatter (D-038). Handled: `the_fields_of_a_record_do_not_count_as_growth`, `superseding_a_record_does_not_break_its_entry`, `only_a_little_frontmatter_does_not_count`. A symlink to a record with an entry of its own counts whole. Not handled for those, low priority.
- **E-132. A file name that is not Unicode.** It cannot have an entry, because TOML cannot hold it, so such a file over its limit always fails. Not handled, low priority.
- **E-133. A baseline and a submodule or nested repository.** An import that leads into one, but to no file, has an unknown size, because the submodule may not be checked out or may be at another commit. The entry of the file that has the import stays, and `loadline baseline` says why. Handled: `a_file_with_an_import_in_a_submodule_that_is_not_checked_out`. An entry for a file inside one is never needed, checked out or not, because Loadline does not check those files. Handled: `a_file_in_a_submodule_needs_no_entry`.

## From real repositories

- **E-060. Files that share one text.** Reported once (D-025). Handled: the tests in `tests/repeats.rs`. Files that import one long file with no limit of its own still get an error each, until that file is given a limit.
- **E-061. A missing import that Git ignores.** A note, because it may exist on other machines (D-025). A person's own ignore file counts, so it can be a note for them and a warning in CI. Handled: the tests about ignored files in `tests/check.rs`, such as `a_missing_file_beyond_a_link_may_be_ignored`.
- **E-062. AGENTS.md inside a skill, a template or vendored code.** Checked like any other, though agents may never load it. A key such as `".agents/**/AGENTS.md"` can set its own limit. Not handled further, low priority.
- **E-063. An entry file in the wrong case, such as `claude.md`.** Not checked, without a word. Agents find it on macOS and Windows but not on Linux. Not handled, low priority.
- **E-064. Skills, rules and commands, such as `SKILL.md`.** Not checked by default. `SKILL.md` was in 188 of 309 repositories, and is the best candidate for a new default. Any of them can have a limit in `loadline.toml`.
- **E-067. An import that a sparse checkout left out.** Reported as missing, with advice to correct the path. Not handled for imports, low priority. For patterns, links and citations such files exist: `files_that_a_sparse_checkout_left_out_exist`.
- **E-068. A named pipe as `core.excludesFile`.** Git waits for it for ever, and so does Loadline. A clone cannot bring that setting with it. Not handled, no plan to.

## Releases

- **E-050. A release that fails half way.** Re-running the failed jobs, or all jobs, finishes it, and changes nothing if it is complete (D-021). Handled in `release.yml`, and tried against stand-ins for crates.io and GitHub. No committed test.
- **E-051. A half-finished release after the workflow files on main have changed.** GitHub does not let a workflow tag a commit whose workflow files differ from those on main. The error says to push the tag by hand or release a new version. Do not merge workflow changes until a release has finished.
- **E-052. No free runner for Apple Silicon.** The job waits, holding nothing up. GitHub may give up on it after 15 minutes or more, and then shows the job as cancelled and the run as failed, though no test ran (D-023). Handled: its own workflows, which say so.
- **E-053. A pre-release version.** Marked as one on GitHub, so gh does not install it, and `after-release.yml` does not check it. Not handled further, no plan to.
- **E-054. An older release finished after a newer one.** It does not become the latest, which is what gh installs, and `after-release.yml` does not check it. Handled in `release.yml`.
- **E-055. crates.io answering with an index from before a publish.** It may be ten minutes old. A second commit with the same version then does nothing if the release exists. If only the tag exists, it stops, and says to wait before deleting the tag. If neither shows yet, the run goes on until crates.io refuses the duplicate. Handled in `release.yml`.
- **E-056. Two version changes merged close together.** GitHub keeps only the newest waiting run, so the older version may be skipped. The newer one is released as usual. Not handled, no plan to.
- **E-057. 0.0.1 has no tag, release or binaries.** It was published before the workflow could make them, and never will have.
- **E-125. Release notes that are wrong once the version is out.** A re-run uses the same text, so only editing the release by hand mends them. Not handled, no plan to.
- **E-126. crates.io cannot be reached while CI runs.** The job for release notes fails on every PR, and says that this is not about the change. Not handled, no plan to.

## Records

- **E-070. A title with a colon, such as `title: Use a: b`.** Not valid YAML. The error says to put quotes around it. Handled in `check`: `frontmatter_that_is_not_valid_names_the_line`. When writing: `any_title_is_read_back_as_it_was_given`.
- **E-071. A title with a hash, such as `title: Fix #12`.** YAML silently reads only `Fix`. A warning names what was lost. Handled in `check`: `a_title_cut_at_a_hash_is_a_warning`. When writing: the same test as E-070.
- **E-072. A pattern without quotes that starts with `*`.** YAML reads `- **/x.md` as an alias and fails. The error says to put quotes around it. Handled: `frontmatter_that_is_not_valid_names_the_line`.
- **E-073. A field given twice.** The parser does not notice, so Loadline must. Handled: tested in `tests/records.rs`.
- **E-074. Frontmatter that never ends, or a rule (`---`) in the body.** Only a first line of `---` starts it. Handled: `frontmatter_that_is_not_valid_names_the_line`.
- **E-075. A `docs/decisions` folder in another format, or another tool's records with the same kind of ID.** `check` never fails because of either without a `[records]` table (D-027). Handled: `without_the_table_there_is_one_note_and_nothing_else`, `decisions_in_another_format_are_left_alone`.
- **E-076. Hostile YAML, such as deep nesting, aliases and tags.** An error, quickly and in little memory. Handled: `hostile_yaml_is_read_quickly`.
- **E-077. Text that looks like an ID, such as `COVID-019` or `RFD-0123`.** Not a citation, because the prefix is part of a longer word. `B-737` in code is why a missing record is only a warning there. Handled: `an_id_is_a_whole_word`.
- **E-078. IDs in records and documents that are examples, as in this project's own specification.** An ID in a code span or block is not checked in Markdown. Handled: `code_in_markdown_cites_nothing`, `backticks_around_an_id_work_everywhere_in_a_document`.
- **E-079. Generated and vendored files full of text like IDs, such as `B-737`.** At most a warning, because they are not managed documents, and only if that type has a record. Handled: `text_that_only_looks_like_a_citation_is_left_alone`. Nothing can silence such a warning in code yet, so `--strict` fails for ever on one.
- **E-080. Links with percent-encoding, spaces, brackets or a different letter case.** Read as GitHub does. A link that differs only in case is broken, because it is on GitHub and Linux. Handled: `links_that_lead_to_files_are_fine`, `a_link_in_the_wrong_case_is_broken_everywhere`.
- **E-081. Links out of the repository.** Not read, and not called broken. Handled: `links_that_are_not_to_files_here_are_left_alone`.
- **E-082. Records next to a log that has not been imported.** `new` never gives out an ID that the log here uses: `it_is_above_what_a_log_mentions`. With a `[records]` table, managed documents that cite entries of the log get errors, so the table should come after `import`, whose output says so. Handled as far as that goes: `following_every_step_makes_check_pass`.
- **E-083. A filter named in the repository's config.** Git runs it whenever it compares the content of a file on disk. `git diff`, `git status` and `git ls-files -m` do. So do `git diff-index` and `git diff-files`, if a file is as new as the index, when looking for renames, and inside submodules (tried with Git 2.43). `git ls-files` with `--stage` or `--others`, the listings that `check` uses, does not. For `--changed`, every filter is switched off (D-031). Handled: the tests in `programs_named_in_the_config` in `tests/changed.rs`.
- **E-084. A mistyped optional field, such as `path:` or `supercedes:`, or a record all in lower case, such as `d-012-x.md`.** An unknown field is allowed, and a name or `id` in lower case is not an ID, so nothing is said. Not handled, low priority.
- **E-085. A mistyped `folder` in `[records.<type>]`.** A note says that no file is in it. Any file there, such as a README, silences it. It also appears if a sparse checkout left the folder out. Handled: `a_folder_for_records_without_any_file_is_a_note`.
- **E-086. A record with several paths, through symlinks.** One record, not a duplicate. Handled: `a_record_with_several_paths_is_no_duplicate`. A symlink to a folder is ignored.
- **E-087. Many huge records.** Only the start of each is kept: `many_huge_records_do_not_fill_the_memory`. Memory still grows with the frontmatter, by up to 3 MB for a hostile record with 32,000 paths. Not handled further, low priority.
- **E-088. Links to files that a site generator makes, and that Git ignores.** Broken for everyone who has not built the site, so an error in a document with a limit. Handled: `a_link_to_an_ignored_file_is_broken`.
- **E-089. Links into submodules and nested repositories.** Not checked, even if they are not cloned. Handled: `links_into_other_repositories_are_left_alone`.
- **E-090. Links in raw HTML, such as `<img src>`, and headings after a `#`.** Not checked. Not handled, low priority.
- **E-091. A link such as `main.rs:12`, without a folder.** Reads as a web address, so nothing is said. With a folder, the error says to write `#L12`: `a_link_to_a_line_says_how_to_write_it`.
- **E-092. An address without `https://`, such as `www.example.com/D-101`.** GitHub links it, but its ID counts as a citation. Not handled, low priority.
- **E-093. A file with two mistakes, one of them its ID.** Another record that supersedes the ID in its `id:` line is told that the ID does not exist, until the file can be read. Not handled, low priority.

## Context

- **E-094. A record with no `paths` that no file cites.** `context .` does not find it, so `status` counts and names it. Handled: `records_that_nothing_leads_to_are_counted`.
- **E-095. Text in a record that imitates Loadline's output.** It is indented, and nothing else is (D-030). Handled: `text_of_a_record_cannot_be_taken_for_anything_else`.
- **E-096. Files marked with `git update-index --assume-unchanged` or `--skip-worktree`.** Git does not compare them, so a sentence names them. Handled: `files_that_git_was_told_not_to_compare_are_named`.
- **E-097. A shallow clone, or a branch that shares no commit with the default one.** More files are listed than changed, and a sentence says so. Handled: `a_shallow_clone_without_the_shared_commit_says_so`.
- **E-098. `--changed` in the middle of a rebase or a merge.** Commits that are not replayed yet are not listed, and while merging the default branch its own changes are. Not handled, low priority.
- **E-099. Changes inside a submodule or a nested repository.** Not looked at, and one sentence names those on disk: `other_repositories_on_disk_are_named_in_one_sentence`. A submodule at another commit is listed as one path: `a_submodule_at_another_commit_is_listed_as_one_path`.
- **E-100. A Git LFS file as new as the index.** May be listed although it did not change. Not handled, no plan to.
- **E-101. Tens of thousands of filters in the config.** Too many for one command line, so changes that are not staged are left out, and a sentence says so.
- **E-102. Another tool's records in the same folders.** Those that start like records but that Loadline cannot read are named on every call. Not handled, low priority.
- **E-103. A `git loadline` alias run from a subfolder.** Git runs it from the top, with the subfolder in `GIT_PREFIX`, which counts only where it can mean that (D-042). Handled: the tests in `tests/alias.rs`. Not handled, low priority: hooks such as `pre-push`, `bisect run` and `rebase -i -x` look the same, so a path that exists both in the subfolder and at the top means the one in the subfolder, and an alias that runs `git` again (`!git loadline`) loses the subfolder, as does one where the user has exported `GIT_SEQUENCE_EDITOR=:`.
- **E-104. Records or files that a sparse checkout left out.** Counted, never called missing. Handled: `records_that_a_sparse_checkout_left_out_are_said_to_be`, `a_changed_file_that_a_sparse_checkout_left_out_is_counted`. A path that was asked about and left out is still also said not to exist.
- **E-105. A cited record that was superseded by nobody knows what.** Named, with the files that may have replaced it. Handled: the tests in `superseded_by_what_is_not_known`.
- **E-106. A superseded record that applies only by its pattern.** Counted as retired. Its replacement is found only by its own `paths` or a citation. `new --supersedes` takes over the `paths` (D-033). Not handled for records written by hand, low priority.
- **E-107. A folder of records that is itself a submodule.** `context` says that it found none there. Not handled, low priority.
- **E-108. Hundreds of records with hundreds of patterns each that start with `**/`.** `check` and `context` take minutes. Not handled, low priority.
- **E-109. A file marked `--skip-worktree` by hand and then deleted.** `context` says that a sparse checkout left it out, and the advice does not bring it back. Not handled, low priority.
- **E-110. A folder of records that is a symlink.** Its files are not listed by Git under that path, so `context` says that it found none. Not handled, low priority.
- **E-111. Records that all supersede each other.** Memory stays small, but time grows with the cube of their number: `context` takes 4 seconds for 1,000 and 40 for 2,000. Handled for output and memory: `records_that_supersede_each_other_do_not_fill_the_output`. Not handled for time, no plan to.
- **E-112. Fields that Loadline does not know, such as `severity: critical` in a bug.** `show` and `context` do not print them. Not handled, phase 4 will show whether they are missed.
- **E-113. `show` of an ID that only a symlink's name has.** Says that the file is no record, but not where the link leads. Not handled, low priority.
- **E-123. An ID with thousands of digits.** Printed whole by `status`, which then no longer fits on one screen. Not handled, low priority.
- **E-124. IDs in code that are only examples, as in this project's own tests.** They count as citations, so `context` prints records that have nothing to do with the file. Not handled, phase 4.

## Writing records

- **E-114. An entry of a log that exists only in another branch.** `new` looks only at file names there, so it can give out the same ID. Not handled, low priority.
- **E-115. A record that is not committed in another worktree.** Not seen, so both may take one ID. `check` finds it after the merge. Not handled, low priority.
- **E-116. Killed while writing.** The old record is always whole. A new record that is empty or cut short, both names of a renamed one, or a `.loadline-*.tmp` may stay. So may only some of the records of a log, and running `import --write` again completes them. Not handled, low priority.
- **E-117. Replacing the text of a record makes a new file.** Hard links are cut, and extended attributes and another owner are lost. Permissions stay. Not handled, no plan to.
- **E-118. Fields in `_template.md`.** Not taken over, and a note names them. Not handled further, low priority.
- **E-119. stdout that is closed, as with `>&-`.** Rust opens it as `/dev/null`, so the path is lost and nothing says so. A stdout that fails is noticed. Not handled, low priority.
- **E-120. Hostile trees in a branch, such as ones that point to themselves many times.** Read once each, to a depth of 50 folders. Handled: tested in `tests/new.rs`.
- **E-121. File names in scripts with vowel signs, or with accents that macOS and Git may write in two ways.** Signs of Indic and South-East Asian scripts stay, and accents typed as a character of their own are dropped from the name but not the title. Handled: tested in `src/new.rs`. A few letters, such as vowels typed in two parts in Bengali, may still change on macOS. Not handled, low priority.
- **E-122. A folder of records with a name that Windows reserves, such as `NUL`.** Not handled, low priority.

## Importing logs

- **E-134. Text of a log that no entry has.** Listed with its lines. So is every ID there that no entry and no record has, with the reason why it is no entry. Handled: `an_id_outside_entries_is_named_with_where_it_is`, `every_line_is_in_one_piece_whatever_the_log_looks_like`.
- **E-135. A list item with a plain ID, and its title on the next line.** No entry, because text may only have wrapped there, and listed with that reason. With a separator after the ID, or marks around it, it is one. An ID with no text at all is an entry whose title is the ID, and the preview says so. Not handled further, low priority.
- **E-136. A list of tasks, such as `- [x] B-001: Crash`.** Each is an entry. The tick gives no status, and stays in the text. Handled: `an_item_with_a_box_to_tick_is_an_entry_that_keeps_it`.
- **E-137. An anchor such as `<a name="d-002"></a>` above a heading, or a closing `</details>`.** Goes to the end of the entry before it. Not handled, low priority.
- **E-138. A section below another whose status it contradicts, such as `### Deprecated` below `## Accepted`.** Gives the status of the parent, unless the type has that status itself (D-039). Not handled, no plan to.
- **E-139. Several ways to read a date in one log.** A date in a nested item counts only if it is not further in than the text of the entry, so one below `- ` with four spaces does not, while one with two does. Not handled, low priority.
- **E-140. A record that was edited after its import, and then `import` again.** Refused, because the texts differ, and the message has a way out for each case: the record was corrected, the log is right, or they are different things. The second also covers a record that was cut short because the first run was killed. Handled: `a_record_with_another_text_is_a_clash`, `a_record_that_was_corrected_after_the_import_can_leave_the_log`.
- **E-141. `---` directly below a paragraph.** Markdown reads the paragraph as a heading, so it ends the entry above, and none of it is in a record. Listed with its first words, the reason and the way out. So is any other heading that gives no status, such as a line `# make install` outside code, and text between two `---` at the very start, which counts as frontmatter. One that would be an entry or give a status has to be settled first, unless the log underlines all of those (D-040): the tests in `underlined`. If it is the only one of its kind, nothing can tell it from a real one, and only the preview shows it. Handled: `text_that_markdown_reads_as_a_heading_is_named`, `text_between_two_lines_at_the_start_is_named`.
- **E-142. Two runs of `import --write` at the same moment.** There is no lock. One may fail and undo its part, or find part of the records there. No file is lost, and running it again completes them. Handled: `runs_at_the_same_moment_do_not_harm_each_other`, `runs_at_the_same_moment_keep_the_entries_of_long_records`. If there is a baseline and every record is over its limit, the entries may be missing afterwards. `check` then fails, and says which. Not handled further, low priority.
- **E-143. A web address with a link directly after it, such as `https://a.b[x](y.md)`.** GitHub takes all of it as one address. Loadline corrects the part that looks like a link. Not handled, low priority.
- **E-144. Thousands of records on macOS.** Handled by not syncing new files (D-040). The tests with a thousand records on the macOS runner cover it.
- **E-145. An entry in the baseline that is there before the import, but smaller than the record.** Not raised. The output names it, and `check` fails until somebody shortens the record. Handled: `an_entry_that_is_there_already_stays`.
- **E-146. A log that underlines most of its entries with `---`, and has one written with `#`, or an index item whose ID has no heading.** Every underlined entry is named as something to settle, although they are all meant. Nothing is lost, and changing the one entry settles it, but the message does not say that. Not handled, low priority.
- **E-147. A log that underlines all its entries, with a sentence such as `D-001 is older.` above a `---`.** Nothing tells it from an entry, so only the repeated ID is reported, with advice that does not fit. Not handled, low priority.
- **E-148. A second `init` with a file that went over its limit in between.** It keeps its error, and the output says that `init` does not excuse it. Handled: `a_file_that_became_too_long_between_two_runs_gets_no_entry`, `an_error_from_before_is_not_hidden`. A block that has grown gets room, and nothing else does: `a_block_that_has_grown_gets_room_and_nothing_else_does`.
- **E-149. A block that somebody edited.** What is between the marks is replaced, and the output says that it differed: the tests that start with `a_block_that_somebody_edited`. Broken marks are refused: the tests that start with `a_block_without_both_marks`. So is a file that ends in open code: `a_file_that_ends_in_open_code_is_refused`.
- **E-150. AGENTS.md that is a symlink to CLAUDE.md, or the other way round**, also when Git checked it out as a text file (E-008). The block goes into the real file. A link that led nowhere until `init` created its target gets room too: `a_link_to_a_file_that_is_created_has_room_too`. Handled: the tests in `links` of `tests/init.rs`.
- **E-151. AGENTS.md over its limit before the block, where the error of CLAUDE.md covers it** (D-025), and a baseline that has neither. The block may give it an error of its own, so `check` counts one more. The same happens with other entry files that import each other. All were too long before and get no room. The output calls it no new problem, although the line is new. Not handled, low priority.
- **E-152. CLAUDE.md that is a folder.** `init` leaves it, and says so in a step. Handled as far as that goes.
- **E-153. `init` killed between creating a file and filling it.** The file is empty, so every command stops with exit code 2 and says what is missing. After `version = 1` is added to an empty baseline as told, `init` no longer accepts files that are too long. Deleting the empty file is better. Not handled, low priority.
- **E-154. A form feed or vertical tab alone on a line after an open HTML block at the end of AGENTS.md.** Other Markdown parsers take the start of the block as part of that HTML. Not handled, low priority.
- **E-155. A CLAUDE.local.md or an ignored `.claude/CLAUDE.md`, which stops Claude Code from reading AGENTS.md for whoever has it.** A step says which line to add: the tests that start with `a_personal_file`. Somebody who solved it with a setting of Claude Code gets the step on every run. Not handled for those, low priority.
- **E-156. Several runs of `init` at the same moment.** One finishes, and the others exit with 2 and have changed nothing. A run may also read a file that another has created and not yet filled, and then exits with 2. Handled, see B-007: `runs_at_the_same_moment_do_no_harm`. With pauses put in to provoke it, and a baseline that was there already, 1 of 120 groups of four runs left an entry that is too small, so that `check` fails, and 2 left a file out, which the next run writes. Not handled further, low priority.
- **E-157. A CLAUDE.local.md that another entry file imports.** Adding the line that a step prints may take that file over its entry, and the step does not say so. Not handled, low priority. Neither is a `[records]` table that was written by hand before the logs were imported: `init` then does not name them. The note of `check` names `loadline init` instead of the table for that reason.
- **E-158. A hook, a hook manager or `core.hooksPath` that is there already.** Nothing is written, and the lines to add are printed. After they are added to a file that serves more than this hook, each run still names the file, because only the manager knows what runs before a commit. Handled: `a_hook_manager_gets_lines_to_add_and_no_hook`, `a_manager_without_lines_is_named_with_its_file`, `every_version_of_husky_gets_what_it_needs`, `a_mention_of_the_check_that_no_commit_runs_does_not_count`, `the_hook_of_loadline_in_a_shared_folder_runs_the_check`, `a_hook_of_somebody_else_stays_and_can_run_the_check_too`, `nothing_is_written_where_the_folder_of_hooks_was_chosen`.
- **E-159. A hook that Git's config defines**, which Git can do from version 2.54. Both hooks run, so one that runs Loadline too checks twice. Not handled, low priority.
- **E-160. A hook manager that is not noticed**: prek in `pyproject.toml` or `Cargo.toml`, cargo-husky, `hk.local.pkl`, or one in a subfolder that has not set `core.hooksPath`. A hook is then installed, which the manager may replace. The same goes for a `package.json` over 10 MB. If Husky's folder is outside the repository, nothing in it is read, so each run prints the lines again. Not handled, low priority.
- **E-161. Commits for which Git runs no `pre-commit`**: a rebase, and a merge, cherry-pick or revert without conflicts (tried with Git 2.43 and 2.56). Only CI checks them, and the output of `init --hook` speaks of `git commit`. Not handled, low priority.
- **E-162. A `gh` that hangs in the hook** makes the commit hang. The real one took 0.05 seconds without the extension. Old versions (2.4 to at least 2.7) ask GitHub for the newest version of each extension when they list them, so a network that never answers makes a commit hang there. From 2.10 they do not. It is only asked if there is no `loadline` on the `PATH`. Not handled, low priority.
- **E-163. Two runs of `init --hook` at once.** One succeeds, and the other usually exits with 2 and says to try again. Handled as far as that goes.
- **E-164. A script of somebody's own that mentions `loadline check` without running it**, such as in an `echo`, in a comment after another command, or after an `exit`, or that ignores the result, as in `loadline check || true`. It counts as running it. Not handled, low priority.
- **E-165. A log whose entries are list items with another prefix**, such as `- **BUG-001. Title**`. `init` does not name it, but `import` explains what to do. Not handled further, low priority.
- **E-166. A log with a known prefix that `init` leaves out**: fewer than three entries, a small part of a larger document, or IDs that several logs use. In the trial about 30 files, most of them one group that uses the same IDs again. Not handled, on purpose (D-045).
- **E-167. An entry that says another status than it gets**, in a line or its title. The line decides, and what does not decide is quoted, also if it is no status. Handled: `a_line_of_the_entry_decides_before_headings_and_the_option`, `what_does_not_decide_is_named`.
- **E-168. IDs with too few digits**, such as `KI-1`. Refused, with the way out. Handled: `an_id_with_too_few_digits_has_a_way_out`.
- **E-169. Records that Git ignores.** `check` cannot see them, so the output says to correct the `.gitignore`. Handled: `a_second_import_of_records_that_git_ignores_says_so`.
- **E-170. A line for the baseline that is a token too small.** A step gives the line for a CLAUDE.md that is too long, and a later step of the same run adds backticks to a file that it loads. `check` then says what to do. Not handled, low priority.
- **E-171. A Loadline that crashes in a hook.** The commit stops, in the hook of Loadline and with the lines for somebody's own script. Handled: `a_loadline_that_cannot_run_stops_the_commit_and_says_so`, `an_extension_that_cannot_run_stops_the_commit_too`, `the_printed_lines_tell_a_loadline_that_fails_from_none`. If an extension of gh cannot start, the hook says that the check failed, below gh's own message. With the lines for Lefthook, which ask `loadline --version`, the commit goes through. Not handled there, low priority.
- **E-172. `gh loadline` as an alias of gh and not an extension.** It is not in the list of extensions, so the hook takes Loadline as not installed. The same goes for a gh that cannot read its own config, and for `GH_FORCE_TTY` with a number so small that gh shortens the names. Not handled, low priority.
- **E-173. A status in another language**, such as `**状态**：已关闭`. It is not known, so the entry gets the status of its heading or of `--status`. The output says that only English words are read. Not handled further, low priority.
- **E-174. A prefix that is a reserved name on Windows**, such as `CON`. Its folder cannot exist there. Not handled, low priority.
- **E-175. A sentence that takes a decision back**, such as "This was later reverted", or a title that is struck through or has a ❌. It is not quoted (D-045). Not handled, on purpose.
- **E-176. An entry that says that it supersedes another one**, as text. `import` says nothing about the other one, which gets the status of its heading. Not handled, low priority.
- **E-177. A block of Loadline without its end mark, or there twice, in a log.** `import` takes it as text. `init` refuses the file, with the repair, unless it is another file than AGENTS.md. Not handled, low priority.
