#!/usr/bin/env bash
set -euo pipefail

CALLER_PWD="$PWD"
ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

usage() {
  cat <<'EOF'
Usage: ./scripts/package-app.sh [options]

Build frontend + Rust release binaries and assemble a macOS .app bundle.

Options:
  --gpui               Build the native GPUI app (faro_gpui) instead of the Tauri app
  --output-dir <dir>   Output directory (default: <repo>/dist)
  --target <triple>    Rust target triple (e.g. aarch64-apple-darwin, x86_64-apple-darwin)
  --skip-checks        Skip scripts/guardrails.sh
  --no-cli             Skip building and copying the faro CLI binary
  --no-sign            Skip codesign
  -h, --help           Show this help message

Environment:
  CODESIGN_IDENTITY    Signing identity (default: "-" for ad-hoc signing)
EOF
}

if [ "$(uname -s)" != "Darwin" ]; then
  echo "ERROR: package-app.sh only supports macOS (Darwin)." >&2
  exit 1
fi

OUTPUT_DIR="$ROOT_DIR/dist"
TARGET=""
SKIP_CHECKS=0
NO_CLI=0
NO_SIGN=0
GPUI=0

while [ $# -gt 0 ]; do
  case "$1" in
    --gpui)
      GPUI=1
      shift
      ;;
    --output-dir)
      [ $# -ge 2 ] || { echo "ERROR: --output-dir requires an argument" >&2; exit 1; }
      case "$2" in
        /*) OUTPUT_DIR="$2" ;;
        *) OUTPUT_DIR="$CALLER_PWD/$2" ;;
      esac
      shift 2
      ;;
    --target)
      [ $# -ge 2 ] || { echo "ERROR: --target requires an argument" >&2; exit 1; }
      TARGET="$2"
      shift 2
      ;;
    --skip-checks)
      SKIP_CHECKS=1
      shift
      ;;
    --no-cli)
      NO_CLI=1
      shift
      ;;
    --no-sign)
      NO_SIGN=1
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

if [ "$GPUI" -eq 1 ]; then
  REQUIRED_TOOLS="cargo rustc plutil"
else
  REQUIRED_TOOLS="node npm cargo rustc plutil"
fi
for cmd in $REQUIRED_TOOLS; do
  if ! command -v "$cmd" >/dev/null 2>&1; then
    echo "ERROR: Required tool '$cmd' not found in PATH." >&2
    exit 1
  fi
done
if [ "$NO_SIGN" -eq 0 ] && ! command -v codesign >/dev/null 2>&1; then
  echo "ERROR: Required tool 'codesign' not found in PATH." >&2
  exit 1
fi

TAURI_CONF="$ROOT_DIR/apps/gui/src-tauri/tauri.conf.json"
ICON_ICNS="$ROOT_DIR/apps/gui/src-tauri/icons/icon.icns"

if [ "$GPUI" -eq 1 ]; then
  if [ -f "$TAURI_CONF" ] && command -v node >/dev/null 2>&1; then
    APP_NAME="$(node -e 'const c = require(process.argv[1]); process.stdout.write(String(c.productName || "Faro"));' "$TAURI_CONF")"
    BUNDLE_ID="$(node -e 'const c = require(process.argv[1]); process.stdout.write(String(c.identifier || "io.faro.desktop"));' "$TAURI_CONF")"
    TAURI_VERSION="$(node -e 'const c = require(process.argv[1]); process.stdout.write(String(c.version || ""));' "$TAURI_CONF")"
  else
    APP_NAME="Faro"
    BUNDLE_ID="io.faro.desktop"
    TAURI_VERSION=""
  fi
else
  if [ ! -f "$TAURI_CONF" ]; then
    echo "ERROR: Missing $TAURI_CONF" >&2
    exit 1
  fi
  APP_NAME="$(node -e 'const c = require(process.argv[1]); process.stdout.write(String(c.productName || "Faro"));' "$TAURI_CONF")"
  BUNDLE_ID="$(node -e 'const c = require(process.argv[1]); process.stdout.write(String(c.identifier || "io.faro.desktop"));' "$TAURI_CONF")"
  TAURI_VERSION="$(node -e 'const c = require(process.argv[1]); process.stdout.write(String(c.version || ""));' "$TAURI_CONF")"
fi
if [ ! -f "$ICON_ICNS" ]; then
  echo "ERROR: Missing $ICON_ICNS" >&2
  exit 1
fi

VERSION="$(awk '
  /^\[workspace\.package\]/ { in_section = 1; next }
  /^\[/ { in_section = 0 }
  in_section && /^[[:space:]]*version[[:space:]]*=/ {
    line = $0
    sub(/^[^"]*"/, "", line)
    sub(/".*$/, "", line)
    print line
    exit
  }
' "$ROOT_DIR/Cargo.toml")" || {
  echo "ERROR: Failed to read [workspace.package] version from Cargo.toml" >&2
  exit 1
}
if [ -z "$VERSION" ]; then
  echo "ERROR: Failed to read [workspace.package] version from Cargo.toml" >&2
  exit 1
fi

if [ -n "$TAURI_VERSION" ] && [ "$VERSION" != "$TAURI_VERSION" ]; then
  echo "Inconsistent Cargo and Tauri versions" >&2; exit 1
fi

if [ "$GPUI" -eq 0 ] || command -v node >/dev/null 2>&1; then
  node scripts/sync-version.mjs
fi
if [ "$SKIP_CHECKS" -eq 0 ]; then
  echo "==> Running guardrails..."
  bash "$ROOT_DIR/scripts/guardrails.sh"
fi

if [ "$GPUI" -eq 1 ]; then
  echo "==> Skipping GUI frontend build (--gpui)"
else
  echo "==> Building GUI frontend..."
  if [ ! -d "$ROOT_DIR/apps/gui/node_modules" ]; then
    npm --prefix "$ROOT_DIR/apps/gui" ci
  fi
  npm --prefix "$ROOT_DIR/apps/gui" run build
fi

if [ -n "$TARGET" ]; then
  TARGET_TRIPLE="$TARGET"
  BIN_DIR="$ROOT_DIR/target/$TARGET/release"
  CARGO_TARGET_ARGS=(--target "$TARGET")
else
  TARGET_TRIPLE="$(rustc -vV | awk '/^host:/ {print $2}')"
  BIN_DIR="$ROOT_DIR/target/release"
  CARGO_TARGET_ARGS=()
fi

TARGET_ARCH="${TARGET_TRIPLE%%-*}"
if [ "$TARGET_ARCH" = "aarch64" ]; then
  LS_MIN_OS="11.0"
else
  LS_MIN_OS="10.15"
fi

if [ "$GPUI" -eq 1 ]; then
  echo "==> Building faro_gpui (release, target=${TARGET_TRIPLE})..."
  cargo build --locked --release -p faro_gpui ${CARGO_TARGET_ARGS[@]+"${CARGO_TARGET_ARGS[@]}"}
  GUI_BIN="$BIN_DIR/faro_gpui"
else
  echo "==> Building faro-gui (release, target=${TARGET_TRIPLE})..."
  cargo build --locked --release -p faro-gui ${CARGO_TARGET_ARGS[@]+"${CARGO_TARGET_ARGS[@]}"}
  GUI_BIN="$BIN_DIR/faro-gui"
fi

if [ "$NO_CLI" -eq 0 ]; then
  echo "==> Building faro-cli (release, target=${TARGET_TRIPLE})..."
  cargo build --locked --release -p faro-cli ${CARGO_TARGET_ARGS[@]+"${CARGO_TARGET_ARGS[@]}"}
fi

if [ ! -f "$GUI_BIN" ]; then
  echo "ERROR: Expected binary not found at $GUI_BIN" >&2
  exit 1
fi

mkdir -p "$OUTPUT_DIR"
OUTPUT_DIR="$(cd "$OUTPUT_DIR" && pwd)"
APP_BUNDLE="$OUTPUT_DIR/${APP_NAME}.app"

echo "==> Assembling ${APP_BUNDLE}..."
rm -rf "$APP_BUNDLE"
mkdir -p "$APP_BUNDLE/Contents/MacOS" "$APP_BUNDLE/Contents/Resources"

cp "$GUI_BIN" "$APP_BUNDLE/Contents/MacOS/${APP_NAME}"
chmod 755 "$APP_BUNDLE/Contents/MacOS/${APP_NAME}"
cp "$ICON_ICNS" "$APP_BUNDLE/Contents/Resources/icon.icns"
printf 'APPL????' > "$APP_BUNDLE/Contents/PkgInfo"

cat > "$APP_BUNDLE/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>zh_CN</string>
  <key>CFBundleDisplayName</key>
  <string>${APP_NAME}</string>
  <key>CFBundleExecutable</key>
  <string>${APP_NAME}</string>
  <key>CFBundleIconFile</key>
  <string>icon.icns</string>
  <key>CFBundleIdentifier</key>
  <string>${BUNDLE_ID}</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>${APP_NAME}</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>${VERSION}</string>
  <key>CFBundleVersion</key>
  <string>${VERSION%%-*}</string>
  <key>LSMinimumSystemVersion</key>
  <string>${LS_MIN_OS}</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>NSAppSleepDisabled</key>
  <true/>
</dict>
</plist>
EOF

plutil -lint "$APP_BUNDLE/Contents/Info.plist" >/dev/null

if [ "$NO_CLI" -eq 0 ]; then
  CLI_BIN="$BIN_DIR/faro"
  if [ ! -f "$CLI_BIN" ]; then
    echo "ERROR: Expected CLI binary not found at $CLI_BIN" >&2
    exit 1
  fi
  cp "$CLI_BIN" "$OUTPUT_DIR/faro"
  chmod 755 "$OUTPUT_DIR/faro"
fi

CODESIGN_IDENTITY="${CODESIGN_IDENTITY:--}"
if [ "$NO_SIGN" -eq 0 ]; then
  echo "==> Code-signing ${APP_BUNDLE} (identity: ${CODESIGN_IDENTITY})..."
  if [ "$CODESIGN_IDENTITY" = "-" ]; then
    codesign --force --deep --sign - "$APP_BUNDLE"
  else
    codesign --force --deep --options runtime --timestamp --sign "$CODESIGN_IDENTITY" "$APP_BUNDLE"
    if [ "$NO_CLI" -eq 0 ] && [ -f "$OUTPUT_DIR/faro" ]; then
      echo "==> Code-signing CLI binary ($OUTPUT_DIR/faro)..."
      codesign --force --options runtime --timestamp --sign "$CODESIGN_IDENTITY" "$OUTPUT_DIR/faro"
      codesign --verify --strict "$OUTPUT_DIR/faro"
    fi
  fi
  codesign --verify --deep --strict "$APP_BUNDLE"
fi

APP_SIZE="$(du -sh "$APP_BUNDLE" | awk '{print $1}')"
echo ""
echo "PASS: App package ready"
echo "  App:     $APP_BUNDLE ($APP_SIZE)"
if [ "$NO_CLI" -eq 0 ]; then
  CLI_SIZE="$(du -sh "$OUTPUT_DIR/faro" | awk '{print $1}')"
  echo "  CLI:     $OUTPUT_DIR/faro ($CLI_SIZE)"
fi
echo "  Version: $VERSION ($TARGET_ARCH)"
