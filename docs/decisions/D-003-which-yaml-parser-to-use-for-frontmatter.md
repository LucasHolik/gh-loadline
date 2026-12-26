---
id: D-003
title: Which YAML parser to use for frontmatter
status: superseded
date: 2026-12-24
---

- **Context**: `serde_yaml` is no longer maintained. Needed at the start of phase 2.
- **Findings, 2026-12-24** (crates.io and the RustSec database): `serde_yml` and `libyml` have advisories (RUSTSEC-2025-0068, RUSTSEC-2025-0067), so they are ruled out, as is `yaml-rust` (RUSTSEC-2024-0320). `serde_norway` and `serde_yaml_ng` are forks with no release since 2024. `saphyr` 0.4.1 (November 2026) and `yaml-rust2` 0.13.2 (November 2026) are active and small. `serde-saphyr` 3.1.0 (December 2026) is active, but much larger and needs Rust 1.89.
- **Options**: one of the active parsers, or a small parser for a documented subset of YAML. The last adds no dependency, but would reject valid YAML that people write by hand.
- **Choice**: neither. See D-026.
- **Decided by**: overseer, 2026-12-24.
