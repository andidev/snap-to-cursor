#!/usr/bin/env bash
# Builds the release app, signed with the self-made "andidev" certificate (docs/release.md).
#
#   scripts/build-mac.sh
#   SNAPTOCURSOR_SIGNING_IDENTITY=other scripts/build-mac.sh
#
# macOS ties permissions such as Accessibility to the app's signature. An ad-hoc build
# ("-") counts as a new app every time, so the permission has to be granted again after
# each update. A build signed with the same certificate keeps it. Releases from CI are
# signed with the same certificate, so a local build and a release are one app to macOS.
#
# The certificate is self-signed and not trusted, so `security find-identity -v` doesn't
# list it; codesign signs with it anyway. Without it in the keychain the build falls back
# to ad-hoc signing.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
IDENTITY="${SNAPTOCURSOR_SIGNING_IDENTITY:-andidev}"

if security find-identity -p codesigning 2>/dev/null | grep -q "\"$IDENTITY\""; then
  echo "signing with the \"$IDENTITY\" certificate"
  export APPLE_SIGNING_IDENTITY="$IDENTITY"
else
  echo "no \"$IDENTITY\" certificate in the keychain (see docs/release.md); signing ad-hoc" >&2
fi

# The updater bundle is signed with the updater key (docs/release.md, "Updater key"). The
# password comes from TAURI_SIGNING_PRIVATE_KEY_PASSWORD in the caller's environment.
UPDATER_KEY="$HOME/.tauri/snaptocursor-updater.key"
if [[ -z "${TAURI_SIGNING_PRIVATE_KEY:-}" && -f "$UPDATER_KEY" ]]; then
  TAURI_SIGNING_PRIVATE_KEY="$(cat "$UPDATER_KEY")"
  export TAURI_SIGNING_PRIVATE_KEY
fi
if [[ -z "${TAURI_SIGNING_PRIVATE_KEY:-}" ]]; then
  echo "no updater key (see docs/release.md); building without the update bundle" >&2
fi

cd "$ROOT"
# The pnpm version comes from package.json's packageManager, which Renovate keeps current. A
# version written here went stale when Renovate moved packageManager to 12: pnpm 10 then tried
# to hand over to 12 and failed.
PNPM_VERSION="$(node -p 'require("./package.json").packageManager.split("@")[1]')"
npx -y "pnpm@$PNPM_VERSION" build
