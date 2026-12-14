#!/usr/bin/env bash
set -euo pipefail
if [ "$#" -ne 2 ]; then echo "Usage: bash scripts/verify-dmg.sh /path/Faro.app /path/Faro.dmg" >&2; exit 2; fi
app="$1"
dmg="$2"
mountpoint="$(mktemp -d "${TMPDIR:-/tmp}/faro-verify.XXXXXX")"
attached=0
cleanup() {
  if [ "$attached" = 1 ]; then hdiutil detach "$mountpoint"; fi
  rmdir "$mountpoint" 2>/dev/null || true
}
trap cleanup EXIT
(cd "$(dirname "$dmg")" && shasum -a 256 -c "$(basename "$dmg").sha256")
hdiutil attach -readonly -nobrowse -noautoopen -mountpoint "$mountpoint" "$dmg" >/dev/null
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

