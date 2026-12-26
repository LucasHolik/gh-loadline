---
id: E-006
title: Terminal control characters in file names or content
status: handled
paths:
  - src/text.rs
---

Stripped or escaped before printing, so a repository cannot alter the terminal. Handled: `messages_from_git_are_kept_but_made_safe_to_print`, `printable_escapes_control_characters`. New output must go through `text::printable`.
