# Bugs

## Open

None.

## Fixed

### B-007. Two runs of `init` at once can lose the block in AGENTS.md

- **Steps**: start `loadline init` four times at the same moment in a repository with an AGENTS.md. Now and then one exits with 0, but AGENTS.md has no block. Two runs replaced it with the same text, then the slower one could not create a file that the other had created, and undid its own changes, and with them those of the other. The next run repairs it. CI on Linux found it.
- **Severity**: medium. No text of a person is lost, but the output is false.
- **Location**: `src/init.rs`, which changed AGENTS.md before it created files, and `Repo::write`.
- **Status**: fixed in phase 3, part 6a. New files come first, so that a run that is too late stops before it changes one. If only replacements are left, one that another run of `init` has made already is not undone (`Change::Ensure`). Other commands undo their own work, because two runs of `new` do not do the same. Regression tests: `new_files_come_before_one_that_is_changed`, `a_change_that_another_run_has_made_is_no_failure`, and `runs_at_the_same_moment_do_no_harm`.

### B-006. `import` takes a part of Loadline's block into a record

- **Steps**: an AGENTS.md whose last section is a log. `loadline init` adds its block below it. `loadline import AGENTS.md --write` then ends the last record with the mark that starts the block, or with the whole block if the entries have `#` headings. Whoever removes the entry from AGENTS.md as `import` shows it removes the mark too, and the next `init` refuses the file and says how to repair it.
- **Severity**: medium. Nothing is lost, but the record has text that is no part of the entry.
- **Location**: `src/logs/split.rs`, which does not know the marks.
- **Status**: fixed in phase 3, part 6a. The block is a piece of its own that ends the entries above it. Regression tests: `the_block_of_loadline_is_in_no_record`, `the_block_of_loadline_is_a_piece_of_its_own`.

### B-005. `new` says that there is nothing to do about a mention that `check` already fails on

- **Steps**: D-001 cites `D-050`, which no record has, so `check` fails. `loadline new decision x` gives out `D-051` and says that the mention of `D-050` is probably an entry of a log, and that there is nothing to do.
- **Severity**: low.
- **Location**: `src/new.rs`, which only looks at new findings.
- **Status**: fixed in phase 2, part 6. `renumber` said the same, and an error beyond the ten that the text shows was missed too. Regression test: `a_mention_that_check_found_before_is_explained_truly`.

### B-004. `context` does not pass on Git's warnings

- **Steps**: make `a/.gitignore` a symlink to `.gitignore`, so that Git warns while it lists files. `check`, `show` and `status` say so. `loadline context .` does not, although a record or a file may be missing because of it.
- **Severity**: low.
- **Location**: `src/context.rs`, `gaps`.
- **Status**: fixed in phase 2, part 6. Regression test: `what_git_warned_about_may_be_missing`.

### B-003. `context` calls a replacement unknown although one is known

- **Steps**: D-002 supersedes D-001. D-003 mentions D-001 in a `supersedes` that cannot be read. A file cites D-001. D-002 is printed, and then a line says "Superseded by a record that is not known: D-001", with D-003 as a possible one. "Perhaps also superseded by" would be true.
- **Severity**: low.
- **Location**: `src/context/report.rs`.
- **Status**: fixed in phase 2, part 4. Regression test: `is_only_perhaps_so_if_a_replacement_is_known`.

### B-002. A test of speed was too slow on macOS

- **Steps**: `files_that_load_many_others_with_errors_are_compared_quickly` went over its 20 seconds on `macos-26-intel`, because its files needed 180,000 path lookups. It would have stopped the release of 0.1.0.
- **Severity**: medium.
- **Location**: `tests/repeats.rs`.
- **Status**: fixed in phase 1, part 6, before merging, by giving the test files that share one import. Its bound is the same. Comparing files that import each other is also about six times faster for 1,000 of them. CI on macOS covers it.

### B-001. A config with very many keys was slow

- **Steps**: a `loadline.toml` with 100,000 limits took 30 seconds, because finding the line of each key read the file from the start.
- **Severity**: low.
- **Location**: `src/config.rs`.
- **Status**: fixed in phase 1, part 4. Regression test: `tens_of_thousands_of_findings_are_reported_quickly`.
