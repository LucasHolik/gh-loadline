# Rough plan

## End goal

A repository worked on by AI coding agents stays easy to load. The files agents read stay within a size limit because a check fails when they do not, and `loadline context <path>` hands an agent every decision, bug and edge case that applies to the code it is about to change. [spec.md](spec.md) has the detail.

## Phases

All of them are finished. [completed_plan.md](completed_plan.md) says what each one built and taught.

### Phase 0: name claim

Publish `loadline` 0.0.1 to crates.io, with a small but useful `loadline check`.

**Done when** `cargo install loadline` works, and gives a tool that reports the size of a repository's AGENTS.md and CLAUDE.md.

### Phase 1: check

`loadline check` becomes useful in any repository with no setup: it finds every agent entry file, follows imports, applies default limits, and reads limits from `loadline.toml`. It gains `--json`. The full release workflow builds binaries for every platform.

**Done when** v0.1.0 is on crates.io and the releases page, `check` handles the edge cases listed for this phase, its speed on 5,000 files has been measured, and this repository's CI runs it on itself.

### Phase 2: records

Decisions, bugs and edge cases become one file each. `check` validates records and links, and `new`, `show`, `status`, `context` and `renumber` arrive.

**Done when** v0.2.0 is released and `loadline context <path>` returns the right records, by glob and by citation, within a fixed size.

### Phase 3: adoption

`init`, the baseline, the pre-commit hook and `import` let an existing repository adopt Loadline without failing on its first day or rewriting its history by hand.

**Done when** v0.3.0 is released and a repository with large logs can go from nothing to a passing `check` with `init` and `import`.

### Phase 4: use it on itself

Import this repository's own logs, replace the matching rules in AGENTS.md with Loadline's block, fix what that teaches us, and write a README for strangers.

**Done when** v0.4.0 is released and the success criteria at the end of the specification have been assessed honestly. v1.0.0 waits until the user has used Loadline in another repository.

### Later, only if wanted

npm, a GitHub Action, Homebrew, and a Claude Code hook that supplies `context` when an agent opens a file. Default limits for skills and other agent files, such as `SKILL.md` (E-064).
