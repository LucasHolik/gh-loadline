# Decisions

The starting decisions are in [spec.md](spec.md). This file records what has been decided since, and anything that changes the specification.

## Open

### D-003. Which YAML parser to use for frontmatter

- **Context**: `serde_yaml` is no longer maintained. Needed at the start of phase 2.
- **Findings, 2026-12-24** (crates.io and the RustSec database): `serde_yml` and `libyml` have advisories (RUSTSEC-2025-0068, RUSTSEC-2025-0067), so they are ruled out, as is `yaml-rust` (RUSTSEC-2024-0320). `serde_norway` and `serde_yaml_ng` are forks with no release since 2024. `saphyr` 0.4.1 (November 2026) and `yaml-rust2` 0.13.2 (November 2026) are active and small. `serde-saphyr` 3.1.0 (December 2026) is active, but much larger and needs Rust 1.89.
- **Options**: one of the active parsers, or a small parser for a documented subset of YAML. The last adds no dependency, but would reject valid YAML that people write by hand.
- **Leaning towards**: `saphyr`, reading into a generic value so that unknown fields are kept and errors can name a line. Compare it with `yaml-rust2` on error positions, nesting limits and dependency tree before closing this.

## Closed

### D-001. Condense the agent instructions

- **Context**: AGENTS.md came from a setup template of about 5,000 estimated tokens, and must stay under 4,000 with extra permissions and handover rules added.
- **Choice**: keep every rule that changes what an agent does, merge the overlapping ones, and drop the explanations. Rules about asking the user are replaced by the permissions in section 1 and the short stop list in section 8.
- **Decided by**: overseer, 2026-12-24.

### D-002. Publish a binary only, from a single crate

- **Options**: a library with a thin binary, a workspace, or one binary crate.
- **Choice**: one binary crate with internal modules. A public library would be an interface to keep stable that nobody has asked for. A library target can be added later without breaking anyone.
- **Decided by**: overseer, 2026-12-24.

### D-004. How to count estimated tokens

- **Context**: the specification says characters divided by 4, rounded up. The same commit must give the same result everywhere, but Git on Windows may check files out with CRLF line endings.
- **Choice**: count Unicode scalar values, count a CRLF pair as one character, and ignore a leading byte order mark. Bytes that are not valid UTF-8 count as one replacement character for each invalid sequence.
- **Decided by**: overseer, 2026-12-24.

### D-005. Use clap for the command line

- **Options**: `clap`, a smaller parser such as `lexopt`, or the standard library.
- **Choice**: `clap` 4 with derive. It is widely used and actively maintained. Its generated help and suggestions for mistyped commands matter, because agents learn the tool from `--help` and from errors. It also exits with 2 on wrong usage, as the specification asks. The cost is about ten small dependencies.
- **Decided by**: overseer, 2026-12-24.

### D-006. Supported Rust version and platforms

- **Choice**: edition 2024, with a declared minimum of Rust 1.88, because `globset`, which phase 1 is expected to need, requires it. CI checks that version as well as stable. Raising it is allowed in any minor release. Loadline targets Linux, macOS and Windows on amd64 and arm64, and CI tests each operating system.
- **Decided by**: overseer, 2026-12-24.

### D-007. Keep CI free of unnecessary actions

- **Choice**: use only `actions/checkout`, pinned to a commit SHA, and the Rust toolchain already on the runners. No cache action, because the build is small and each third-party action is code to trust.
- **Decided by**: overseer, 2026-12-24.

### D-008. Repository URL while the repository is called `loadline`

- **Context**: the specification expects `gh-loadline`, which `gh extension install` needs. The repository is currently called `loadline`.
- **Choice**: use the current URL in package metadata. GitHub redirects old URLs after a rename, so nothing published breaks. Renaming is left to the user, because it affects their existing clones. The README must not offer the gh route until the name is right and binaries exist.
- **Decided by**: overseer, 2026-12-24.

### D-009. Test macOS on Intel runners

- **Context**: GitHub is short of arm64 macOS runners. On 2026-12-24 a `macos-latest` job here waited 15 minutes and was cancelled without starting, and other projects have reported the same since November. A missing runner would block every merge and release.
- **Choice**: run the macOS tests on `macos-26-intel`, a standard runner that is free for public repositories. Loadline has no code that depends on the processor, so this still covers how macOS behaves. Return to `macos-latest` when its queue is reliable.
- **Decided by**: overseer, 2026-12-24.
