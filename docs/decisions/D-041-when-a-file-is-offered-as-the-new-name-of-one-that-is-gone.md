---
id: D-041
title: When a file is offered as the new name of one that is gone
status: accepted
date: 2026-12-25
paths:
  - src/baseline/renamed.rs
---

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
