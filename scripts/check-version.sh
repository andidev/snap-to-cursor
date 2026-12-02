#!/usr/bin/env bash
# Checks that a release tag matches the app's version everywhere it is written.
#
#   scripts/check-version.sh v0.1.0
#
# Exits 1, naming each file that differs, so a release is never built from a tag that
# doesn't match the app it would ship.
set -euo pipefail

ROOT="${REPO_ROOT:-$(git rev-parse --show-toplevel)}"
tag="${1:?usage: check-version.sh vX.Y.Z}"

if [[ "$tag" != v* ]]; then
  echo "tag $tag must start with v, e.g. v0.1.0" >&2
  exit 1
fi
want="${tag#v}"

# The version under [package], not a dependency's.
cargo_version() {
  awk '/^\[/{section=$0} section=="[package]" && /^version *=/{gsub(/.*= *"|".*/, ""); print; exit}' "$1"
}

status=0
compare() {
  local file="$1" have="$2"
  if [[ "$have" != "$want" ]]; then
    echo "$file has version $have, but the tag is $tag" >&2
    status=1
  fi
}

compare apps/desktop/src-tauri/tauri.conf.json "$(jq -r .version "$ROOT/apps/desktop/src-tauri/tauri.conf.json")"
compare apps/desktop/src-tauri/Cargo.toml "$(cargo_version "$ROOT/apps/desktop/src-tauri/Cargo.toml")"
compare apps/desktop/package.json "$(jq -r .version "$ROOT/apps/desktop/package.json")"

exit $status
