#!/usr/bin/env bash
# Builds the macOS app (`pnpm build`). The update bundle needs the updater key
# (docs/release.md); without it, as when building from source, it is skipped.
set -euo pipefail
if [[ -n "${TAURI_SIGNING_PRIVATE_KEY:-}" ]]; then
  exec cargo tauri build "$@"
fi
echo "no updater key: building without the update bundle" >&2
exec cargo tauri build --config '{"bundle":{"createUpdaterArtifacts":false}}' "$@"
