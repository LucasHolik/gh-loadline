---
id: D-047
title: What Loadline's block replaces in AGENTS.md
status: accepted
date: 2026-12-26
paths:
  - AGENTS.md
  - docs/*/_template.md
---

- **Context**: `init` added a block of 220 tokens to AGENTS.md, which has rules of its own about the same things. The rules had to become shorter than they were before the block.
- **Choice**: what the block says is not repeated: how to find what applies to a file, how to record something, and to keep files within their limits. What a record should say is in a `_template.md` in each folder, so it is read only by whoever writes one. Implementers and reviewers run `loadline context` themselves, because an overseer who picks records by hand passes on only what they remember.
- **The command here** is `cargo run -q --locked --`, not an installed release, because `loadline.toml` may need something that is not released yet.
- **Ruled out**: moving whole sections of AGENTS.md to other files. An agent that does not open them would miss a rule, and importing them saves nothing.
- **Decided by**: overseer, 2026-12-26.
