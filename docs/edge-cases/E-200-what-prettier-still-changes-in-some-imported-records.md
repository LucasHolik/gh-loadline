---
id: E-200
title: What Prettier still changes in some imported records
status: accepted
date: 2026-12-28
paths:
  - src/logs/moved/spaces.rs
  - src/markdown/blocks.rs
---

Found by comparing the records of random logs with Prettier 3.10.3 (D-055). Accepted, because all but the first are rare, none changes what a record says, and one run of `prettier --write` settles them. That has to come after the last import of the log: `import` may not recognise a record that Prettier changed, and then refuses the log and writes nothing, as for any edited record (E-140).


- A rule in an entry that is a list item. Prettier writes `***` in an item and `---` elsewhere, which is not white space.
- `<!-- prettier-ignore -->`, a blank line and then a list, in an item, or that comment at the end of any entry to which a definition is added: Prettier removes the blank line in the record.
- What the two parsers read differently: a table directly below a list or quote that ends in one, `<br />`, `<img>`, indented code or a tag such as `{% raw %}` directly below a table, such a tag directly above a definition, `<br>` or `<img>` directly below a list with text directly below that, `$$` directly below text, and some quotes directly below text.
- A code span over two lines, of which the second has more spaces than its indent.
- A line such as `[a]: b.md 'T'` directly below the title of an item, which is text there and a definition in the record. The output of `import` names it.
