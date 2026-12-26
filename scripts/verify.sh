#!/usr/bin/env bash
# Usage: scripts/verify.sh [folder with another git]
#
# Runs all tests, clippy and formatting on the checkout that holds this script:
# builds once, then runs three things at a time. Prints one line for each, and
# the output of whatever fails. Exits with 0 only if every one of them ran and
# passed. The ignored tests are not run.
#
# Permissions do not stop root, so tests of them skip themselves as root. As
# root, the tests therefore run without the capabilities behind that, if
# `setpriv` can drop them. Tests that skip themselves anyway are listed, with
# the reason they print, and are not a failure.
#
# Where `flock` exists, runs in other checkouts wait for each other, because
# tests with a time bound fail when many things run at once.
set -u
cd "$(dirname "$0")/.." || exit 2
if [ -n "${1:-}" ]; then
  other="$(cd "$1" && pwd)" || exit 2
  export PATH="$other:$PATH"
fi
git --version || exit 2

out="$(mktemp -d)" || exit 2
export out
trap 'rm -rf "$out"' EXIT
if command -v flock > /dev/null; then
  # Opened for reading, because another user may have created it.
  lock="${TMPDIR:-/tmp}/loadline-verify.lock"
  [ -e "$lock" ] || : > "$lock"
  if ! exec 9< "$lock"; then
    echo "running without the lock, so do not start a run in another checkout"
  elif ! flock -n 9; then
    echo "waiting for a run in another checkout"
    flock 9
  fi
fi

# In a copy of a checkout with its `target`, Cargo would use the old binary.
find src tests -name '*.rs' -exec touch {} +
# The names of the test binaries are read from what Cargo prints.
export CARGO_TERM_COLOR=never CARGO_TERM_QUIET=false CARGO_TERM_VERBOSE=false
if ! cargo test --locked --no-run > "$out/build" 2>&1; then
  cat "$out/build"
  echo "FAILED: the build"
  exit 1
fi
binaries=()
while IFS= read -r binary; do
  binaries+=("$binary")
done < <(sed -n 's/^ *Executable [^(]*(\(.*\))$/\1/p' "$out/build")
# One for the unit tests and one for each file in tests/.
files=(tests/*.rs)
if [ "${#binaries[@]}" -ne $((${#files[@]} + 1)) ]; then
  cat "$out/build"
  echo "FAILED: found ${#binaries[@]} test binaries, not $((${#files[@]} + 1))"
  exit 1
fi

# What runs a test binary: nothing, or a command that drops the capabilities.
# Without them, root cannot use a checkout, temporary folder or Git that is below
# a closed folder of another user, so `ls` tries all three. The lookup in PATH
# skips such a Git without a word, so the tests would use the next one.
export drop=""
if [ "$(id -u)" -eq 0 ]; then
  capabilities="-dac_override,-dac_read_search"
  drop="setpriv --bounding-set=$capabilities --inh-caps=$capabilities"
  if ! reason="$($drop ls "$PWD" "$out" "$(command -v git)" 2>&1 > /dev/null)"; then
    echo "the tests keep all permissions of root: $reason"
    drop=""
  fi
fi

# Arguments: a name, then a command. Leaves a file only if the command passes.
run() {
  local name="$1" start="$SECONDS"
  shift
  if "$@" > "$out/$name.log" 2>&1; then
    touch "$out/$name.passed"
    echo "ok    $name, $((SECONDS - start)) s$(sed -n 's/^test result: ok\. \([0-9]* passed\).* \([0-9]* ignored\).*/, \1, \2/p' "$out/$name.log")"
  else
    echo "FAIL  $name"
    # Without the output of the tests that passed.
    sed -e '/\.\.\. ok$/d' -e '/^successes:$/,/^failures:$/d' "$out/$name.log" | tail -n 60
  fi
}
check() {
  # shellcheck disable=SC2086 # $drop is several words, or none.
  case "$1" in
    clippy) run clippy cargo clippy --locked --all-targets -- -D warnings ;;
    fmt) run fmt cargo fmt --check ;;
    *) run "$(basename "$1")" $drop "$1" --show-output ;;
  esac
}
export -f run check
# With it, tests print past what is searched for tests that skipped themselves.
unset RUST_TEST_NOCAPTURE
export CARGO_MANIFEST_DIR="$PWD" RUST_TEST_THREADS=2
all=(clippy fmt "${binaries[@]}")
# shellcheck disable=SC2016 # The inner shell expands it.
printf '%s\0' "${all[@]}" | xargs -0 -P 3 -n 1 bash -c 'check "$1"' _
status=$?
# A test that skips itself prints why, below a line with its name.
awk '
  FNR == 1 { file = FILENAME; sub(/.*\//, "", file); sub(/-[0-9a-f]+\.log$/, "", file); test = "" }
  /^---- .* stdout ----$/ { test = $2 }
  test != "" && /^skipped(,| in part,) because / {
    print "skip  " file ", " test ": " $0
    test = ""
    count++
  }
  END { print (count + 0) (count == 1 ? " test skipped itself" : " tests skipped themselves") }
' "$out"/*.log
passed=("$out"/*.passed)
[ -e "${passed[0]}" ] || passed=()
if [ "$status" -ne 0 ] || [ "${#passed[@]}" -ne "${#all[@]}" ]; then
  echo "FAILED: ${#passed[@]} of ${#all[@]} passed"
  exit 1
fi
echo "ALL ${#all[@]} PASSED"
