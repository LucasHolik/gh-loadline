---
id: E-034
title: A partial clone that lacks a `.gitignore` object
status: accepted
paths:
  - src/repo.rs
---

Older Git stops, giving exit code 2. Newer Git (2.55) treats the file as absent and says nothing, so an entry file that it would have re-included can be missed. Fetching it would break E-018. It happens in a sparse checkout without cone mode that leaves out the `.gitignore` at the top. Not handled, low priority.
