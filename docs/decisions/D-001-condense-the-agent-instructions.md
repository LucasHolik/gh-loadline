---
id: D-001
title: Condense the agent instructions
status: accepted
date: 2026-12-24
paths:
  - AGENTS.md
---

- **Context**: AGENTS.md came from a setup template of about 5,000 estimated tokens, and must stay under 4,000 with extra permissions and handover rules added.
- **Choice**: keep every rule that changes what an agent does, merge the overlapping ones, and drop the explanations. Rules about asking the user are replaced by the permissions in section 1 and the short stop list in section 8.
- **Decided by**: overseer, 2026-12-24.
