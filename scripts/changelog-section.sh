#!/usr/bin/env bash
# Prints the CHANGELOG.md section of one version, without its heading: the release notes.
#
#   scripts/changelog-section.sh 0.1.0
#
# Exits 1 when CHANGELOG.md has no "## [<version>]" section.
set -euo pipefail

ROOT="${REPO_ROOT:-$(git rev-parse --show-toplevel)}"
version="${1:?usage: changelog-section.sh X.Y.Z}"

body="$(awk -v v="$version" '
  /^## \[/ { if (found) exit; if (index($0, "## [" v "]") == 1) { found = 1; next } }
  found { print }
' "$ROOT/CHANGELOG.md")"

if [[ -z "${body//[[:space:]]/}" ]]; then
  echo "CHANGELOG.md has no section for $version" >&2
  exit 1
fi
# Trim blank lines at both ends.
printf '%s\n' "$body" | sed -e '/./,$!d' | sed -e :a -e '/^\n*$/{$d;N;ba' -e '}'
