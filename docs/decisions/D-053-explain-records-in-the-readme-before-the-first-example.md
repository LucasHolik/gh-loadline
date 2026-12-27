---
id: D-053
title: Explain records in the README before the first example
status: accepted
date: 2026-12-27
paths:
  - README.md
---

- **Context**: the user saw that the README assumes their own way of working. Decisions, bugs and edge cases had half a sentence below an example, and nothing said where they are kept, what their statuses mean or when they are written.
- **Choice**: a section "How it works" before the example. It tells entry files from records, and has the three types with their statuses, the folders, and the steps before a change, with it and before the commit. The rules stay in the reference.
- **Room**: the limit of the README stays at 2,500 tokens. What the new section says better went from the other sections, and so did the second example of `new`.
- **Ruled out**: a page of its own, because a newcomer needs this before the first example, and a higher limit.
- **How it was tested**: an agent with only the README explained the workflow back, and what it had to guess is now in the text. A reviewer followed every claim about records with the binary.
- **Decided by**: overseer, 2026-12-27, after a request of the user.
