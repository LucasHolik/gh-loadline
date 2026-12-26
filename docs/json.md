# JSON output

With `--json`, `check`, `context`, `show` and `status` print one JSON object on one line, even if they cannot do their work. Only wrong usage of the command line prints none. The exit codes are the same as without it.

Every object starts with these:

| Field | Meaning |
| --- | --- |
| `version` | The version of this format, now 1. It changes only if a field or kind is removed or changes meaning. New ones may appear without it, so ignore any that you do not know. |
| `status` | `passed`, `failed` if the exit code is 1, or `error` if the command could not run. |
| `error` | Only with the status `error`, in place of everything below. It has a `message`, and for a mistake in `loadline.toml` or `loadline-baseline.toml` also the `path` and usually the `line`. |

Fields that do not apply are left out. A `path` is the real one, except that bytes that are not Unicode are replaced. A `message` has control characters replaced, so that it is safe to print, though one that quotes Git may have several lines.

## `check`

| Field | Meaning |
| --- | --- |
| `findings` | Each has a `severity`, a `kind`, a `message` and a `next_step`. Most have the `path` of the file to change. Those about a record or its folder, a link, a citation or a merge conflict have the `line`, unless it is about something that is not there. Those about an import have the `import`, without the `@` or the punctuation after it, and those about a limit or an entry of `ignore_ids_in` in `loadline.toml`, or an entry of `loadline-baseline.toml`, have the `line`. One about a file over its limit may have `also_loaded_by`, the paths of the other files that it names. |
| `files` | The `path`, `tokens`, `limit` and `import_count` of each file measured. `tokens` includes the imports. A file is left out if its size is unknown, because it cannot be read or something it imports is too large to read. `import_count` counts each file once, with those that imports lead to. `baseline` is the size that `loadline-baseline.toml` lets the file keep, only if it is over its limit and the entry is above that limit. `counted_tokens` is the size that is compared with `baseline`, only for a record with a `baseline`, and only if it is not `tokens`: up to 250 tokens of the frontmatter of a record do not count. Such a file is an error if `counted_tokens`, or `tokens` if that is not there, is more than `baseline`. |
| `binary_files_skipped` | How many binary files only a key with a wildcard matched. |

| Severity | Kinds |
| --- | --- |
| `error` | `file-over-limit`, `file-over-baseline`, `file-too-large-to-read`, `file-unreadable`, `import-too-large-to-read`, `record-no-frontmatter`, `record-invalid-frontmatter`, `record-missing-field`, `record-invalid-field`, `record-wrong-name`, `record-wrong-folder`, `record-duplicate-id`, `record-supersedes-missing`, `record-supersedes-loop`, `record-not-superseded`, `record-superseded-by-none`, `pattern-matches-nothing`, `link-broken`, `citation-missing-in-document`, `merge-conflict` |
| `warning` | `import-missing`, `import-broken-link`, `import-backslash`, `import-too-deep`, `import-not-a-file`, `import-unreadable`, `limit-matches-nothing`, `limit-on-folder`, `config-ignored`, `baseline-not-needed`, `baseline-file-gone`, `baseline-ignored`, `record-title-cut`, `citation-missing-elsewhere`, `citation-superseded`, `ignore-matches-nothing` |
| `note` | `import-binary`, `import-from-home`, `import-from-outside`, `import-ignored`, `large-file`, `git-warning`, `record-not-checked`, `record-folder-empty`, `citations-not-checked` |

A merge conflict in the frontmatter of a record is `record-invalid-frontmatter` if records are checked, and `merge-conflict` otherwise.

## `context`

The `status` is `passed` whenever the command could run.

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
| `unreplaced_records` | Superseded records that are cited, but whose replacement is not known, or perhaps not all of it. Each has the `id`, the `path` and `line` that cite it, and if they apply `replaced_id`, the ID cited there, `perhaps_by`, up to three files that may be the replacement, and `also_replaced_by`, the IDs of up to three records that did replace it. `more_replacements` counts the others of these. |
| `no_records_in` | The folders where Loadline looked, if it found no records at all. |
| `missing_records` | IDs that are cited but that no record has, each with an `id`, `path` and `line`. |
| `missing_paths`, `gaps` | Paths that do not exist, and sentences that say what could not be looked at, or that the IDs in a file that was named were ignored. |
| `cut` | For each list above that was cut to stay within the limit, how many entries are missing. |

## `show`

The `status` is `failed` if an ID leads to no record that can be printed. `no_records_in` is as for `context`, and so is `gaps`, which here also says if files share an ID, or if one has an ID in its name that is not its own.

| Field | Meaning |
| --- | --- |
| `records` | The records, in the order asked. Each has the fields that `context` gives, without `reasons`, and `paths` and `supersedes`. A superseded one also has `replaced_by`, the IDs of all records that replaced it in the end, and `unreplaced_records`, up to ten records on the way there whose replacement is not known. Each of those has an `id`, and if they apply `perhaps_by`, `also_replaced_by` and `more_replacements`, as for `context`, or a `message` with the reason. `more_unreplaced_records` counts the others. |
| `missing_records` | IDs that no record has. Each has the `id` as it was typed, a `message`, a `next_step` and `nearest`, the IDs that may have been meant. |
| `unreadable` | Files that have an ID asked for but cannot be used, as in `context`. If an ID is missing, also those whose ID nobody can tell, without an `id`. |

## `status`

The `status` is `passed` whenever the command could run. `gaps` and `no_records_in` are as for `context`.

| Field | Meaning |
| --- | --- |
| `record_counts` | How many records have each status. Each has a `type`, `status`, `group` and `count`. |
| `open_records` | Every open record, by type, the highest ID first, with the fields that `context` gives, without `reasons` and `body`. |
| `unlinked_records` | Open and active records without `paths` that no file in Git's list cites, in the same form. |
| `files` | As for `check`, but the one that uses most of its limit first. |
| `unmeasured_files` | The paths of files with a limit whose size is not known. |
| `unreadable` | Records that cannot be used, as for `context`. Open and active ones with a pattern that is not valid are here too, although they are counted. |
