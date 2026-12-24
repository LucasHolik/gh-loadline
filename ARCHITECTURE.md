# Architecture

A map of the code as it is now. [docs/spec.md](docs/spec.md) says where it is going.

Loadline is one Rust crate that builds one binary, `loadline`. It has no library target (D-002).

## Modules

| Module | Responsibility | Interface |
| --- | --- | --- |
| `src/main.rs` | Parses the command line, prints the result and chooses the exit code: 0 fine, 1 problems found, 2 wrong usage or failure. | none |
| `src/check.rs` | The `check` command. Decides which files are entry files, holds the limit, and words each problem. | `run(&Repo) -> Report`. `Report::passed()`, and `Display` gives the text to print. |
| `src/imports.rs` | Finds everything an agent loads with an entry file, by following `@path` imports (D-015). Reads each file once per run. | `Imports::new(&Repo)`, `follow(entry) -> Result<Load, ReadError>`. `Load` has the files counted, those not counted and why, and `tokens()`. |
| `src/repo.rs` | The only module that runs Git or reads the repository's files. Finds the working tree, lists its files, and refuses to read anything outside it. Its `git()` function holds the protections that stop Git running programs named by the repository (E-018). | `Repo::discover()`, `Repo::files() -> &[FilePath]`, `Repo::locate(path) -> Result<FilePath, ReadError>` for the real file after symlinks, `Repo::read(path) -> Result<Vec<u8>, ReadError>`. `FilePath` displays as text that is safe to print. |
| `src/tokens.rs` | Estimates tokens the same way on every platform (D-004). | `estimate(&[u8]) -> usize` |
| `src/text.rs` | Makes text from outside safe to print, and formats numbers. | `printable(&str)`, `thousands(usize)` |

`main` opens a `Repo` and passes it to `check::run`, which picks the entry files from `Repo::files` and asks `Imports` for the load of each. `Imports` reads through `Repo` and measures with `tokens::estimate`.

Two rules keep this safe. Files are read only through `Repo`, and any text that came from the repository, the file system or Git passes through `text::printable` before it is printed.

## Tests

`tests/check.rs` and `tests/cli.rs` run the built binary. `tests/common/mod.rs` provides `Sandbox`, which makes temporary repositories cut off from the Git settings of whoever runs the tests. Unit tests sit in the modules.

## Workflows

- `.github/workflows/ci.yml`: formatting, clippy, the minimum Rust version, and tests on Linux, macOS and Windows for every PR.
- `.github/workflows/release.yml`: publishes the crate when a push to main brings a version that crates.io lacks (D-010).
