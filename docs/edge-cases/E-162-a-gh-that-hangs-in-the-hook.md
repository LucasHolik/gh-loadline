---
id: E-162
title: A `gh` that hangs in the hook
status: accepted
paths:
  - src/hook.rs
---

makes the commit hang. The real one took 0.05 seconds without the extension. Old versions (2.4 to at least 2.7) ask GitHub for the newest version of each extension when they list them, so a network that never answers makes a commit hang there. From 2.10 they do not. It is only asked if there is no `loadline` on the `PATH`. Not handled, low priority.
