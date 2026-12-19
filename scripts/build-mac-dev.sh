#!/usr/bin/env bash
# Builds a dev copy of the Mac app, "SnapToCursor Dev", installs it in ~/Applications and opens it.
#
#   scripts/build-mac-dev.sh
#   scripts/build-mac-dev.sh --no-open
#   SNAPTOCURSOR_DEV_SIGNING_IDENTITY="Apple Development: Name (ID)" scripts/build-mac-dev.sh
#
# For trying a branch on the Mac next to the installed app, from any worktree or session:
# - Its own app id (dev.andidev.snaptocursor.dev) and name, so its Screen Recording and
#   Accessibility permissions are its own entries and never touch the installed app's. Its
#   settings are its own too.
# - Signed with an Apple Development certificate from the keychain (the first one, or the one
#   named above), so macOS keeps its permissions across rebuilds: they are tied to the app id
#   and certificate, not to the build. Without one it is signed ad hoc, and macOS asks again
#   after every rebuild.
# - Always installed at the same place, ~/Applications/SnapToCursor Dev.app, so there is one
#   dev copy whichever worktree built it.
#
# macOS doesn't add a new app to Screen & System Audio Recording by itself: the first time,
# add ~/Applications/SnapToCursor Dev.app there with +, switch it on, and open it again.
# Run only one of SnapToCursor and SnapToCursor Dev at a time: they use the same shortcuts.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
APP_ID="dev.andidev.snaptocursor.dev"
NAME="SnapToCursor Dev"
DEST="$HOME/Applications/$NAME.app"
OPEN=1
[[ "${1:-}" == "--no-open" ]] && OPEN=0

IDENTITY="${SNAPTOCURSOR_DEV_SIGNING_IDENTITY:-}"
if [[ -z "$IDENTITY" ]]; then
  IDENTITY="$(security find-identity -v -p codesigning 2>/dev/null | sed -n 's/.*"\(Apple Development: [^"]*\)".*/\1/p' | head -1)"
fi
if [[ -n "$IDENTITY" ]]; then
  echo "signing with \"$IDENTITY\""
else
  echo "no Apple Development certificate in the keychain: signing ad hoc, so macOS asks for permissions again after every rebuild" >&2
  IDENTITY="-"
fi

# The overrides as JSON, built by node so any quote in the certificate's name is escaped.
CONFIG="$(APP_ID="$APP_ID" NAME="$NAME" IDENTITY="$IDENTITY" node -e '
  const e = process.env;
  process.stdout.write(JSON.stringify({
    identifier: e.APP_ID,
    productName: e.NAME,
    bundle: { createUpdaterArtifacts: false, macOS: { signingIdentity: e.IDENTITY } },
  }));
')"

cd "$ROOT"
# As in build-mac.sh: the pnpm version from package.json's packageManager.
PNPM_VERSION="$(node -p 'require("./package.json").packageManager.split("@")[1]')"
pnpm() { npx -y "pnpm@$PNPM_VERSION" "$@"; }
export PATH="$HOME/.cargo/bin:$PATH"
pnpm --filter @snaptocursor/phone build
pnpm --filter @snaptocursor/settings build
pnpm --filter @snaptocursor/desktop tauri build --bundles app --config "$CONFIG"

BUILT="$ROOT/apps/desktop/src-tauri/target/release/bundle/macos/$NAME.app"
# Quit a running dev copy before replacing it.
osascript -e "quit app id \"$APP_ID\"" >/dev/null 2>&1 || true
for _ in $(seq 1 20); do
  pgrep -f "$NAME.app/Contents/MacOS/" >/dev/null || break
  sleep 0.5
done
mkdir -p "$HOME/Applications"
rm -rf "$DEST"
ditto "$BUILT" "$DEST"
echo "installed $DEST"

if [[ "$OPEN" == 1 ]]; then
  # Launch Services can refuse (-600) right after the bundle is replaced; once more helps.
  open "$DEST" 2>/dev/null || { sleep 2; open "$DEST"; }
fi
