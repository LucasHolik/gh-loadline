---
id: D-034
title: How the next ID is chosen
status: accepted
date: 2026-12-25
paths:
  - src/next_id.rs
  - src/renumber.rs
  - src/repo/names.rs
---

- **Choice**: one above the highest ID of that type in records and file names, here and in every local and remote-tracking branch, and in what Markdown files here mention. The last is for logs that have not been imported (E-082), whose headings may have the ID in backticks, so code counts in headings. Other code does not.
- **Not counted**: a mention with more than six digits, such as `D-20261224`, and IDs that only other files mention, such as `E-404` in code, which are passed over. If a mention decides the number, the output says where it is.
- **Branches**: only names of files, from Git's objects, so nothing is compared and no program runs. In a partial clone nothing is fetched. A branch that cannot be read, is over 50 folders deep or has a listing over 10 MiB is named.
- **`renumber`** refuses if no other record has the ID, because every citation would then lead nowhere. It lists mentions and changes none, because each may mean either record.
- **Decided by**: overseer, 2026-12-25.
