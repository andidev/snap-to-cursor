#!/usr/bin/env bash
# Tests scripts/check-version.sh and scripts/changelog-section.sh against a temporary copy
# of the version files and a sample CHANGELOG, and scripts/tauri-build.sh with a fake cargo.
#
#   bash scripts/test-release-scripts.sh
set -uo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
fails=0

pass() { echo "ok   $1"; }
fail() { echo "FAIL $1"; fails=$((fails + 1)); }

# A fake repo with every version at $1.
make_repo() {
  local dir version="$1"
  dir="$(mktemp -d)"
  mkdir -p "$dir/apps/desktop/src-tauri"
  printf '{\n  "productName": "SnapToCursor",\n  "version": "%s"\n}\n' "$version" \
    > "$dir/apps/desktop/src-tauri/tauri.conf.json"
  printf '[package]\nname = "snaptocursor"\nversion = "%s"\n\n[dependencies]\nfoo = { version = "9.9.9" }\n' "$version" \
    > "$dir/apps/desktop/src-tauri/Cargo.toml"
  printf '{\n  "name": "@snaptocursor/desktop",\n  "version": "%s"\n}\n' "$version" \
    > "$dir/apps/desktop/package.json"
  cat > "$dir/CHANGELOG.md" <<'EOF'
# Changelog

## [Unreleased]

- unreleased line

## [0.1.0] - 2026-12-03

### Added

- first release line
- second release line

## [0.0.9] - 2026-11-01

- older line
EOF
  echo "$dir"
}

check() { REPO_ROOT="$1" bash "$HERE/check-version.sh" "$2"; }
section() { REPO_ROOT="$1" bash "$HERE/changelog-section.sh" "$2"; }

repo="$(make_repo 0.1.0)"

if check "$repo" v0.1.0 >/dev/null 2>&1; then pass "matching tag"; else fail "matching tag"; fi

err="$(check "$repo" v0.2.0 2>&1 >/dev/null)"; code=$?
if [[ $code -ne 0 && "$err" == *tauri.conf.json* ]]; then pass "tag ahead of the files"; else fail "tag ahead of the files (exit $code: $err)"; fi

sed -i '' 's/^version = "0.1.0"/version = "0.1.1"/' "$repo/apps/desktop/src-tauri/Cargo.toml"
err="$(check "$repo" v0.1.0 2>&1 >/dev/null)"; code=$?
if [[ $code -ne 0 && "$err" == *Cargo.toml* && "$err" != *tauri.conf.json* ]]; then pass "Cargo.toml differs"; else fail "Cargo.toml differs (exit $code: $err)"; fi

if check "$repo" 0.1.0 >/dev/null 2>&1; then fail "tag without v accepted"; else pass "tag without v rejected"; fi

repo="$(make_repo 0.1.0)"
out="$(section "$repo" 0.1.0)"; code=$?
if [[ $code -eq 0 && "$out" == *"first release line"* && "$out" == *"second release line"* \
  && "$out" != *"unreleased line"* && "$out" != *"older line"* && "$out" != *"## ["* ]]; then
  pass "changelog section"
else
  fail "changelog section (exit $code): $out"
fi

if section "$repo" 9.9.9 >/dev/null 2>&1; then fail "missing section accepted"; else pass "missing section rejected"; fi

# tauri-build.sh with a fake cargo that prints its arguments.
fakebin="$(mktemp -d)"
printf '#!/bin/sh\necho "$@"\n' > "$fakebin/cargo"; chmod +x "$fakebin/cargo"
build() { PATH="$fakebin:$PATH" bash "$HERE/tauri-build.sh" 2>/dev/null; }

out="$(TAURI_SIGNING_PRIVATE_KEY= build)"
if [[ "$out" == *'"createUpdaterArtifacts":false'* ]]; then pass "build without updater key skips the update bundle"; else fail "build without updater key: $out"; fi

out="$(TAURI_SIGNING_PRIVATE_KEY=dummy build)"
if [[ "$out" == "tauri build" ]]; then pass "build with updater key makes the update bundle"; else fail "build with updater key: $out"; fi

if [[ $fails -eq 0 ]]; then echo "all passed"; else echo "$fails failed"; exit 1; fi
