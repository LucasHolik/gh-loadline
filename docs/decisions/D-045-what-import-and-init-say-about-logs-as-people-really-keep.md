---
id: D-045
title: What `import` and `init` say about logs as people really keep them
status: accepted
date: 2026-12-26
paths:
  - src/init/table.rs
  - src/logs.rs
  - src/logs/foreign.rs
  - src/logs/preview.rs
  - src/logs/status.rs
---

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
