# Architecture

A map of the code as it is now. [docs/spec.md](docs/spec.md) says where it is going.

Loadline is one Rust crate that builds one binary, `loadline`. It has no library target (D-002).

| Path | Responsibility |
| --- | --- |
| `src/main.rs` | Parses the command line. There are no commands yet. |
| `tests/cli.rs` | Runs the built binary and checks its output and exit code. |
| `.github/workflows/ci.yml` | Formatting, clippy, the minimum Rust version, and tests on Linux, macOS and Windows for every PR. |
