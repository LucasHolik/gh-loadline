---
id: E-141
title: "`---` directly below a paragraph"
status: handled
paths:
  - src/logs/preview.rs
  - src/logs/split.rs
---

Markdown reads the paragraph as a heading, so it ends the entry above, and none of it is in a record. Listed with its first words, the reason and the way out. So is any other heading that gives no status, such as a line `# make install` outside code, and text between two `---` at the very start, which counts as frontmatter. One that would be an entry or give a status has to be settled first, unless the log underlines all of those (D-040): the tests in `underlined`. If it is the only one of its kind, nothing can tell it from a real one, and only the preview shows it. Handled: `text_that_markdown_reads_as_a_heading_is_named`, `text_between_two_lines_at_the_start_is_named`.
