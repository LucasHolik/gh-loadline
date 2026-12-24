#!/usr/bin/env bash
# Usage: check-release-notes.sh <version>
#
# Stops unless docs/releases/v<version>.md can be the text of that version's
# GitHub release. ci.yml runs it before a new version is merged, and release.yml
# before anything is built. After that it is too late: the notes come from the
# commit that was published, so only editing the release by hand could mend them.
# Never print the notes: the runner would obey a line that starts with `::`.
set -euo pipefail

version="$1"
notes="docs/releases/v$version.md"
if [ ! -f "$notes" ]; then
  echo "::error::Version $version has no release notes. Write them in $notes."
  exit 1
fi
if ! grep -q '[^[:space:]]' "$notes"; then
  echo "::error::The release notes in $notes are empty. Say there what version $version changes for its users."
  exit 1
fi
# GitHub refuses longer ones, which would only show once the crate is published.
if [ "$(wc -c < "$notes")" -gt 125000 ]; then
  echo "::error::The release notes in $notes are longer than 125,000 bytes, which is too long for a GitHub release."
  exit 1
fi
