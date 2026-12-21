#!/usr/bin/env bash
set -euo pipefail
if [ "$#" -ne 2 ]; then echo "Usage: bash scripts/verify-dmg.sh /path/Faro.app /path/Faro.dmg" >&2; exit 2; fi
app="$1"
dmg="$2"
USE_DISKUTIL_IMAGE=0
if command -v diskutil >/dev/null 2>&1; then
  DISKUTIL_ATTACH_HELP="$(diskutil image attach --help 2>/dev/null || true)"
  if printf '%s' "$DISKUTIL_ATTACH_HELP" | grep -q -- '--readOnly' \
    && printf '%s' "$DISKUTIL_ATTACH_HELP" | grep -q -- '--nobrowse' \
    && printf '%s' "$DISKUTIL_ATTACH_HELP" | grep -q -- '--mountPoint'; then
    USE_DISKUTIL_IMAGE=1
  fi
fi

mountpoint="$(mktemp -d "${TMPDIR:-/tmp}/faro-verify.XXXXXX")"
attached=0
cleanup() {
  if [ "$attached" = 1 ]; then
    if [ "$USE_DISKUTIL_IMAGE" -eq 1 ]; then
      diskutil eject "$mountpoint" >/dev/null 2>&1 || true
    else
      hdiutil detach "$mountpoint"
    fi
  fi
  rmdir "$mountpoint" 2>/dev/null || true
}
trap cleanup EXIT
(cd "$(dirname "$dmg")" && shasum -a 256 -c "$(basename "$dmg").sha256")
if [ "$USE_DISKUTIL_IMAGE" -eq 1 ]; then
  diskutil image attach --readOnly --nobrowse --mountPoint "$mountpoint" "$dmg" >/dev/null
else
  hdiutil attach -readonly -nobrowse -noautoopen -mountpoint "$mountpoint" "$dmg" >/dev/null
fi
attached=1
copy="$mountpoint/$(basename "$app")"
test "$(readlink "$mountpoint/Applications")" = "/Applications"
codesign --verify --strict --deep "$copy"
diff -qr "$app" "$copy"
shasum -a 256 "$app/Contents/MacOS/Faro" "$copy/Contents/MacOS/Faro"
if [ "${PUBLIC_RELEASE:-0}" = 1 ]; then
  codesign --display -vv "$copy" 2>&1 | grep 'Authority=Developer ID Application:'
  xcrun stapler validate "$dmg"
  spctl --assess --type execute --verbose=2 "$copy"
fi
echo "Faro DMG and App match"

