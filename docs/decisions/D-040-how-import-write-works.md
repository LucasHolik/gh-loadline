---
id: D-040
title: How `import --write` works
status: accepted
date: 2026-12-25
paths:
  - src/logs.rs
  - src/logs/create.rs
  - src/logs/moved.rs
  - src/logs/split.rs
  - src/repo/write.rs
---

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
