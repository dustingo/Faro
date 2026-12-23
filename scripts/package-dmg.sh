#!/usr/bin/env bash
set -euo pipefail

CALLER_PWD="$PWD"
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

usage() {
  cat <<'EOF'
Usage: ./scripts/package-dmg.sh [options]

Package an existing macOS .app bundle into a compressed distributable .dmg.

Options:
  --app <path>       Path to .app bundle (default: <repo>/dist/Faro.app)
  --output <path>    Output .dmg path (default: <repo>/dist/<Name>-<Version>-<Arch>.dmg)
  --volname <name>   Mounted DMG volume name (default: CFBundleName from Info.plist)
  --build            Run scripts/package-app.sh first to build the .app bundle
  --gpui             (Deprecated no-op; GPUI is now the default desktop app)
  --skip-checks      Forward --skip-checks to package-app.sh (only with --build)
  -h, --help         Show this help message

Environment:
  CODESIGN_IDENTITY  Optional non-adhoc Developer ID identity to also sign the .dmg
EOF
}

if [ "$(uname -s)" != "Darwin" ]; then
  echo "ERROR: package-dmg.sh only supports macOS (Darwin)." >&2
  exit 1
fi

APP_PATH="$ROOT_DIR/dist/Faro.app"
APP_OVERRIDE=0
OUTPUT_DMG=""
VOLNAME=""
RUN_BUILD=0
SKIP_CHECKS=0

while [ $# -gt 0 ]; do
  case "$1" in
    --gpui)
      shift
      ;;
    --app)
      [ $# -ge 2 ] || { echo "ERROR: --app requires an argument" >&2; exit 1; }
      case "$2" in
        /*) APP_PATH="$2" ;;
        *) APP_PATH="$CALLER_PWD/$2" ;;
      esac
      APP_OVERRIDE=1
      shift 2
      ;;
    --output)
      [ $# -ge 2 ] || { echo "ERROR: --output requires an argument" >&2; exit 1; }
      case "$2" in
        /*) OUTPUT_DMG="$2" ;;
        *) OUTPUT_DMG="$CALLER_PWD/$2" ;;
      esac
      shift 2
      ;;
    --volname)
      [ $# -ge 2 ] || { echo "ERROR: --volname requires an argument" >&2; exit 1; }
      VOLNAME="$2"
      shift 2
      ;;
    --build)
      RUN_BUILD=1
      shift
      ;;
    --skip-checks)
      SKIP_CHECKS=1
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "ERROR: Unknown option: $1" >&2
      usage >&2
      exit 1
      ;;
  esac
done

USE_DISKUTIL_IMAGE=0
if command -v diskutil >/dev/null 2>&1; then
  DISKUTIL_HELP="$(diskutil image create from --help 2>/dev/null || true)"
  if printf '%s' "$DISKUTIL_HELP" | grep -q -- '--volumeName'; then
    USE_DISKUTIL_IMAGE=1
  fi
fi

for cmd in /usr/libexec/PlistBuddy ditto lipo shasum; do
  if ! command -v "$cmd" >/dev/null 2>&1; then
    echo "ERROR: Required macOS tool '$cmd' not found." >&2
    exit 1
  fi
done
if [ "$USE_DISKUTIL_IMAGE" -eq 0 ] && [ ! -x /usr/bin/hdiutil ]; then
  echo "ERROR: Required macOS tool '/usr/bin/hdiutil' not found." >&2
  exit 1
fi

if [ "$RUN_BUILD" -eq 1 ]; then
  BUILD_ARGS=()
  if [ "$APP_OVERRIDE" -eq 1 ]; then
    BUILD_ARGS+=(--output-dir "$(dirname "$APP_PATH")")
  fi
  if [ "$SKIP_CHECKS" -eq 1 ]; then
    BUILD_ARGS+=(--skip-checks)
  fi
  echo "==> Running package-app.sh first..."
  bash "$ROOT_DIR/scripts/package-app.sh" ${BUILD_ARGS[@]+"${BUILD_ARGS[@]}"}
fi

INFO_PLIST="$APP_PATH/Contents/Info.plist"
if [ ! -d "$APP_PATH" ] || [ ! -f "$INFO_PLIST" ]; then
  echo "ERROR: App bundle not found or invalid at: $APP_PATH" >&2
  echo "Run ./scripts/package-app.sh first, or pass --build to build it automatically." >&2
  exit 1
fi

plist_get() {
  /usr/libexec/PlistBuddy -c "Print :$1" "$INFO_PLIST" 2>/dev/null || true
}

APP_NAME="$(plist_get CFBundleName)"
APP_NAME="${APP_NAME:-Faro}"
EXEC_NAME="$(plist_get CFBundleExecutable)"
EXEC_NAME="${EXEC_NAME:-$APP_NAME}"
VERSION="$(plist_get CFBundleShortVersionString)"
VERSION="${VERSION:-0.1.0}"

EXEC_PATH="$APP_PATH/Contents/MacOS/$EXEC_NAME"
if [ ! -x "$EXEC_PATH" ]; then
  echo "ERROR: Executable not found or not executable: $EXEC_PATH" >&2
  exit 1
fi

RAW_ARCHS="$(lipo -archs "$EXEC_PATH" 2>/dev/null || uname -m)"
case "$RAW_ARCHS" in
  *" "*) ARCH="universal" ;;
  arm64|x86_64) ARCH="$RAW_ARCHS" ;;
  *) ARCH="$(uname -m)" ;;
esac

VOLNAME="${VOLNAME:-$APP_NAME}"
if [ -z "$OUTPUT_DMG" ]; then
  OUTPUT_DMG="$ROOT_DIR/dist/${APP_NAME}-${VERSION}-${ARCH}.dmg"
fi

STAGING_DIR="$(mktemp -d "${TMPDIR:-/tmp}/faro-dmg.XXXXXX")"
cleanup() {
  rm -rf "$STAGING_DIR"
}
trap cleanup EXIT

APP_BASENAME="$(basename "$APP_PATH")"
echo "==> Staging DMG contents..."
ditto "$APP_PATH" "$STAGING_DIR/$APP_BASENAME"
ln -s /Applications "$STAGING_DIR/Applications"

OUTPUT_DIR="$(dirname "$OUTPUT_DMG")"
mkdir -p "$OUTPUT_DIR"
OUTPUT_DIR="$(cd "$OUTPUT_DIR" && pwd)"
OUTPUT_DMG="$OUTPUT_DIR/$(basename "$OUTPUT_DMG")"
rm -f "$OUTPUT_DMG"

echo "==> Creating compressed DMG ($OUTPUT_DMG)..."
if [ "$USE_DISKUTIL_IMAGE" -eq 1 ]; then
  diskutil image create from \
    --format UDZO \
    --volumeName "$VOLNAME" \
    "$STAGING_DIR" \
    "$OUTPUT_DMG"
else
  /usr/bin/hdiutil create \
    -volname "$VOLNAME" \
    -srcfolder "$STAGING_DIR" \
    -ov \
    -format UDZO \
    -imagekey zlib-level=9 \
    "$OUTPUT_DMG"
fi

if [ -n "${CODESIGN_IDENTITY:-}" ] && [ "${CODESIGN_IDENTITY}" != "-" ]; then
  echo "==> Signing DMG (identity: ${CODESIGN_IDENTITY})..."
  codesign --force --sign "$CODESIGN_IDENTITY" --timestamp "$OUTPUT_DMG"
fi

if [ "${PUBLIC_RELEASE:-0}" = 1 ]; then
  : "${NOTARY_PROFILE:?Public build needs a notarytool Keychain profile}"
  : "${CODESIGN_IDENTITY:?Public build needs a Developer ID Application identity}"
  codesign --display -vv "$APP_PATH" 2>&1 | grep 'Authority=Developer ID Application:'
  xcrun notarytool submit "$OUTPUT_DMG" --keychain-profile "$NOTARY_PROFILE" --wait
  xcrun stapler staple "$OUTPUT_DMG"
fi

DMG_BASENAME="$(basename "$OUTPUT_DMG")"
SHA_FILE="${OUTPUT_DMG}.sha256"
(
  cd "$OUTPUT_DIR"
  shasum -a 256 "$DMG_BASENAME" > "${DMG_BASENAME}.sha256"
)

bash "$ROOT_DIR/scripts/verify-dmg.sh" "$APP_PATH" "$OUTPUT_DMG"

if [ "${PUBLIC_RELEASE:-0}" = 1 ]; then
  echo "==> Stapling notarization ticket onto ${APP_PATH}..."
  xcrun stapler staple "$APP_PATH"
  xcrun stapler validate "$APP_PATH"
fi

OUTPUT_ZIP="${OUTPUT_DMG%.dmg}.app.zip"
ZIP_BASENAME="$(basename "$OUTPUT_ZIP")"
ZIP_SHA_FILE="${OUTPUT_ZIP}.sha256"
rm -f "$OUTPUT_ZIP" "$ZIP_SHA_FILE"
echo "==> Creating in-app update archive ($OUTPUT_ZIP)..."
ditto -c -k --sequesterRsrc --keepParent "$APP_PATH" "$OUTPUT_ZIP"
(
  cd "$OUTPUT_DIR"
  shasum -a 256 "$ZIP_BASENAME" > "${ZIP_BASENAME}.sha256"
  shasum -a 256 -c "${ZIP_BASENAME}.sha256" >/dev/null
)

DMG_SIZE="$(du -sh "$OUTPUT_DMG" | awk '{print $1}')"
SHA_VALUE="$(awk '{print $1}' "$SHA_FILE")"
ZIP_SIZE="$(du -sh "$OUTPUT_ZIP" | awk '{print $1}')"
ZIP_SHA_VALUE="$(awk '{print $1}' "$ZIP_SHA_FILE")"

echo ""
echo "PASS: DMG and in-app update archive ready"
echo "  DMG:         $OUTPUT_DMG ($DMG_SIZE)"
echo "  DMG SHA-256: $SHA_VALUE ($SHA_FILE)"
echo "  ZIP:         $OUTPUT_ZIP ($ZIP_SIZE)"
echo "  ZIP SHA-256: $ZIP_SHA_VALUE ($ZIP_SHA_FILE)"
