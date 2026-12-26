---
id: E-172
title: "`gh loadline` as an alias of gh and not an extension"
status: accepted
paths:
  - src/hook.rs
---

It is not in the list of extensions, so the hook takes Loadline as not installed. The same goes for a gh that cannot read its own config, and for `GH_FORCE_TTY` with a number so small that gh shortens the names. Not handled, low priority.
