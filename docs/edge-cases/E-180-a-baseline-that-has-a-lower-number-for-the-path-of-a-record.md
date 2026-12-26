---
id: E-180
title: A baseline that has a lower number for the path of a record that `import --write` creates
status: accepted
paths:
  - src/logs/create.rs
  - src/logs/preview.rs
---

The number stays, because no command raises one, so `check` fails, and the output says so at once. Not handled, on purpose.
