#!/usr/bin/env bash
# Usage: check-release-notes.sh <version>
#
# Stops unless docs/releases/v<version>.md can be the text of that version's
# GitHub release. ci.yml runs it before a new version is merged, and release.yml
# before anything is built. After that it is too late: the notes come from the
# commit that was published, so only editing the release by hand could mend them.
# So this looks at the file in the commit, as release.yml does, and not on disk,
# where a symlink would do. Never print the notes: the runner would obey a line
# that starts with `::`.
set -euo pipefail

version="$1"
notes="docs/releases/v$version.md"
entry="$(git ls-tree HEAD -- "$notes")"
if [[ "$entry" != 100* ]]; then # The mode of a file.
  echo "::error::Version $version has no release notes. Write them in $notes, a file and not a symlink, and commit it."
  exit 1
fi

committed="$(mktemp)"
trap 'rm -f "$committed"' EXIT
git cat-file blob "HEAD:$notes" > "$committed"
size="$(wc -c < "$committed")"
# UTF-16 without a mark at the start can be valid UTF-8, but is full of NUL bytes.
# Converting to UTF-16 also refuses numbers too large to be characters.
if ! iconv -f UTF-8 -t UTF-16 "$committed" > /dev/null 2>&1 || [ "$(tr -d '\0' < "$committed" | wc -c)" -ne "$size" ]; then
  echo "::error::The release notes in $notes are not UTF-8 text. Save them as UTF-8 and commit them again."
  exit 1
fi
if ! grep -q '[^[:space:]]' "$committed"; then
  echo "::error::The release notes in $notes are empty. Say there what version $version changes for its users."
  exit 1
fi
# GitHub refuses longer ones, which would only show once the crate is published.
if [ "$size" -gt 125000 ]; then
  echo "::error::The release notes in $notes are longer than 125,000 bytes, which is too long for a GitHub release."
  exit 1
fi
