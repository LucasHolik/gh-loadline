# Architecture

A map of the code as it is now. [docs/spec.md](docs/spec.md) says where it is going.

Loadline is one Rust crate that builds one binary, `loadline`. It has no library target (D-002).

## Modules

| Module | Responsibility | Interface |
| --- | --- | --- |
| `src/main.rs` | Parses the command line, prints the result and chooses the exit code: 0 fine, 1 problems found, 2 wrong usage or failure. | none |
| `src/check.rs` | The `check` command. Holds the entry file names and the limit, and words each problem. | `run(&Repo) -> Report`. `Report::passed()`, and `Display` gives the text to print. |
| `src/repo.rs` | The only module that runs Git or reads the repository's files. Finds the working tree and refuses to read anything outside it. | `Repo::discover()`, `Repo::read(path) -> Result<Vec<u8>, ReadError>` |
| `src/tokens.rs` | Estimates tokens the same way on every platform (D-004). | `estimate(&[u8]) -> usize` |
| `src/text.rs` | Makes text from outside safe to print, and formats numbers. | `printable(&str)`, `thousands(usize)` |

`main` opens a `Repo` and passes it to `check::run`, which reads each entry file through `Repo::read` and measures it with `tokens::estimate`.

Two rules keep this safe. Files are read only through `Repo`, and any text that came from the repository, the file system or Git passes through `text::printable` before it is printed.

## Tests

`tests/check.rs` and `tests/cli.rs` run the built binary. `tests/common/mod.rs` provides `Sandbox`, which makes temporary repositories cut off from the Git settings of whoever runs the tests. Unit tests sit in the modules.

## Workflows

- `.github/workflows/ci.yml`: formatting, clippy, the minimum Rust version, and tests on Linux, macOS and Windows for every PR.
- `.github/workflows/release.yml`: publishes the crate when a push to main brings a version that crates.io lacks (D-010).
