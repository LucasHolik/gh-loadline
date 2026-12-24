#!/usr/bin/env bash
# Usage: published-commit.sh <version>
#
# Prints the commit that this version of the crate was published from, or
# nothing if crates.io does not have it. `cargo publish` records the commit in
# .cargo_vcs_info.json inside the crate. Any other problem is an error, because
# "not published" and "could not find out" must never look the same.
set -euo pipefail

version="$1"
published="$(curl -sSf --retry 3 https://index.crates.io/lo/ad/loadline |
  jq -r --arg v "$version" 'select(.vers == $v) | .vers')"
if [ -n "$published" ]; then
  curl -sSf --retry 3 "https://static.crates.io/crates/loadline/loadline-$version.crate" |
    tar -xzO "loadline-$version/.cargo_vcs_info.json" |
    jq -er .git.sha1
fi
