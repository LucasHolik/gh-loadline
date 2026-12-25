#!/usr/bin/env bash
# Usage: scripts/verify.sh [folder with another git]
#
# Runs all tests, clippy and formatting on the checkout that holds this script:
# builds once, then runs three things at a time. Prints one line for each, and
# the output of whatever fails. Exits with 0 only if everything passes.
#
# Runs in several checkouts wait for each other, because tests with a time bound
# fail when many things run at once. The ignored tests are not run.
set -u
cd "$(dirname "$0")/.." || exit 2
if [ -n "${1:-}" ]; then
  other="$(cd "$1" && pwd)" || exit 2
  export PATH="$other:$PATH"
fi
git --version

out="$(mktemp -d)"
export out
trap 'rm -rf "$out"' EXIT
if command -v flock > /dev/null; then
  exec 9> "${TMPDIR:-/tmp}/loadline-verify.lock"
  flock 9
fi

# In a copy of a checkout with its `target`, Cargo would use the old binary.
find src tests -name '*.rs' -exec touch {} +
if ! cargo test --locked --no-run > "$out/build" 2>&1; then
  cat "$out/build"
  echo "FAILED: the build"
  exit 1
fi

run() {
  local name="$1" start="$SECONDS"
  shift
  if "$@" > "$out/$name" 2>&1; then
    echo "ok    $name, $((SECONDS - start)) s$(sed -n 's/^test result: ok\. \([0-9]* passed\).* \([0-9]* ignored\).*/, \1, \2/p' "$out/$name")"
  else
    touch "$out/failed"
    echo "FAIL  $name"
    grep -v '\.\.\. ok$' "$out/$name" | tail -n 60
  fi
}
export -f run
export CARGO_MANIFEST_DIR="$PWD" RUST_TEST_THREADS=2
{
  echo "clippy cargo clippy --locked --all-targets -- -D warnings"
  echo "fmt cargo fmt --check"
  sed -n 's/.*Executable .*(\(.*\))$/\1/p' "$out/build" | while read -r binary; do
    name="$(basename "$binary")"
    echo "${name%-*} $binary"
  done
} | xargs -P 3 -I{} bash -c 'run {}'
if [ -e "$out/failed" ]; then
  echo "SOMETHING FAILED"
  exit 1
fi
echo "ALL PASSED"
