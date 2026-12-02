#!/usr/bin/env bash
# Builds the release app, signed with the Apple Development certificate of one team.
#
#   scripts/build-mac.sh                 # team JY279B9GCP (the default)
#   SNAPTOCURSOR_TEAM_ID=XXXXXXXXXX scripts/build-mac.sh
#
# macOS ties permissions such as Accessibility to the app's signature. An ad-hoc build
# ("-") counts as a new app every time, so the permission has to be granted again after
# each update. A build signed with the same certificate keeps it.
# With no matching certificate in the keychain, the build falls back to ad-hoc signing.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TEAM="${SNAPTOCURSOR_TEAM_ID:-JY279B9GCP}"

identity=""
while read -r hash; do
  if security find-certificate -a -Z -p 2>/dev/null |
    awk -v h="$hash" '/^SHA-1 hash:/{keep=($3==h)} keep' |
    openssl x509 -noout -subject 2>/dev/null | grep -q "OU *= *$TEAM"; then
    identity="$hash"
    break
  fi
done < <(security find-identity -v -p codesigning | awk '/Apple Development/{print $2}')

if [[ -n "$identity" ]]; then
  echo "signing with the Apple Development certificate of team $TEAM"
  export APPLE_SIGNING_IDENTITY="$identity"
else
  echo "no Apple Development certificate for team $TEAM in the keychain; signing ad-hoc" >&2
fi

cd "$ROOT"
npx -y pnpm@10.29.3 build
