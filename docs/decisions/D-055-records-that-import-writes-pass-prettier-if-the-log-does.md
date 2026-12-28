---
id: D-055
title: Records that import writes pass Prettier if the log does
status: accepted
date: 2026-12-28
paths:
  - src/logs.rs
  - src/logs/**
  - src/markdown/blocks.rs
---

- **Context**: `import` kept the text of an entry byte for byte, apart from the indent of list items and links (D-040). So Prettier changed some records that came from a log which it had nothing against (E-197). The user asked for records that pass, and agreed to change D-040 for it.
- **Choice** (changes "Text" in D-040, and nothing else there): if a log passes `prettier --check` with its default settings, so do the records that `import` makes from it. For that, `import` changes only white space and the length of the dashes below the head of a table, and only where taking the entry out of the log made the difference:
  - An entry that was a list item gets a blank line between two blocks of its text that have none, such as a paragraph and a list, a code block or a quote. In a list item Prettier wants none there, and outside one it does. As for Prettier, two definitions of links stay together, and so does HTML directly below text or other HTML, and what is below `<!-- prettier-ignore -->`.
  - A table that was aligned, and in which a link was corrected, is aligned again. One that was not aligned stays as it is.
  - Definitions of links that are added below one that the entry ends with have no blank line before them.
- **A log that does not pass** is not tidied up. What is wrong in it is still wrong in the records.
- **Imported before** (adds to D-040): an entry also counts as that if its record has the text that 0.4.1 and older versions wrote.
- **Not promised**: other settings or versions of Prettier, code that Prettier breaks at another place because it is no longer indented, and what E-200 lists. The most common of that is a rule in a list item, which Prettier wants as `***` there and as `---` in the record. To write another mark would change what the person wrote, not only how it is laid out.
- **Ruled out**: a key such as `formatter = "prettier"` in `loadline.toml`. The new text reads the same for people who do not use Prettier, so nobody needs the other one. Older versions stop with an error on a key that they do not know, so a team would have to upgrade at once. And it would promise more than Loadline can keep. Running Prettier itself was ruled out too, because Loadline runs nothing but Git.
- **If in doubt, as before**: if the parser reads the new text otherwise than the old one, or cannot tell how wide a link in a table is, the record gets the text that 0.4.1 would have written.
- **How it was tested**: random logs, formatted with Prettier 3.10.3, then imported. Of 10,601 records from logs without rules, tags such as `{% x %}` or `prettier-ignore`, 10 differed. No existing test changed.
- **Decided by**: the user, 2026-12-28, as proposed by the overseer.
