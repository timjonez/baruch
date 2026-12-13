#!/usr/bin/env bash
# Build a macOS .app bundle and .dmg disk image:
#   target/macos/Baruch.app
#   target/macos/baruch-<version>-<arch>.dmg
#
# Must be run on macOS (uses sips, iconutil, codesign, and hdiutil).
#
# Usage: packaging/macos/build-dmg.sh [--no-build]
set -euo pipefail

if [[ "$(uname -s)" != "Darwin" ]]; then
    echo "build-dmg.sh must be run on macOS (Darwin)." >&2
    exit 1
fi

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

PKG=baruch
APP_NAME="Baruch.app"
VERSION="$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)"
RAW_ARCH="$(uname -m)"
case "$RAW_ARCH" in
    arm64) ARCH="aarch64" ;;
    *)     ARCH="$RAW_ARCH" ;;
esac

OUT_DIR="$ROOT/target/macos"
APP_DIR="$OUT_DIR/$APP_NAME"
DMG_STAGE="$OUT_DIR/dmg-stage"
DMG="$OUT_DIR/${PKG}-${VERSION}-${ARCH}.dmg"

if [[ "${1:-}" != "--no-build" ]]; then
    cargo build --release --locked -p baruch
fi

BIN="$ROOT/target/release/baruch"
[[ -x "$BIN" ]] || { echo "missing $BIN" >&2; exit 1; }
[[ -f data/baruch.sqlite.gz ]] || { echo "missing data/baruch.sqlite.gz" >&2; exit 1; }
[[ -f assets/icons/baruch-1024.png ]] || { echo "missing assets/icons/baruch-1024.png" >&2; exit 1; }

rm -rf "$APP_DIR" "$DMG_STAGE" "$DMG"
mkdir -p "$APP_DIR/Contents/MacOS" "$APP_DIR/Contents/Resources"

cp "$BIN" "$APP_DIR/Contents/MacOS/baruch"
chmod 755 "$APP_DIR/Contents/MacOS/baruch"
strip -x "$APP_DIR/Contents/MacOS/baruch" || true

cp data/baruch.sqlite.gz "$APP_DIR/Contents/Resources/baruch.sqlite.gz"
cp data/README.md "$APP_DIR/Contents/Resources/data-sources.md"
cp crates/baruch/fonts/Literata-OFL.txt "$APP_DIR/Contents/Resources/Literata-OFL.txt"

sed "s/@VERSION@/${VERSION}/g" packaging/macos/Info.plist > "$APP_DIR/Contents/Info.plist"

# Build Baruch.icns from the 1024x1024 PNG.
ICONSET_TMP="$(mktemp -d)"
trap 'rm -rf "$ICONSET_TMP" "$DMG_STAGE"' EXIT
ICONSET="$ICONSET_TMP/Baruch.iconset"
mkdir -p "$ICONSET"

SRC_ICON="$ROOT/assets/icons/baruch-1024.png"
sips -z 16 16     "$SRC_ICON" --out "$ICONSET/icon_16x16.png"      >/dev/null
sips -z 32 32     "$SRC_ICON" --out "$ICONSET/icon_16x16@2x.png"   >/dev/null
sips -z 32 32     "$SRC_ICON" --out "$ICONSET/icon_32x32.png"      >/dev/null
sips -z 64 64     "$SRC_ICON" --out "$ICONSET/icon_32x32@2x.png"   >/dev/null
sips -z 128 128   "$SRC_ICON" --out "$ICONSET/icon_128x128.png"    >/dev/null
sips -z 256 256   "$SRC_ICON" --out "$ICONSET/icon_128x128@2x.png" >/dev/null
sips -z 256 256   "$SRC_ICON" --out "$ICONSET/icon_256x256.png"    >/dev/null
sips -z 512 512   "$SRC_ICON" --out "$ICONSET/icon_256x256@2x.png" >/dev/null
sips -z 512 512   "$SRC_ICON" --out "$ICONSET/icon_512x512.png"    >/dev/null
cp "$SRC_ICON"                       "$ICONSET/icon_512x512@2x.png"
iconutil -c icns "$ICONSET" -o "$APP_DIR/Contents/Resources/Baruch.icns"

# Ad-hoc sign so Apple Silicon macOS treats the bundle as locally valid.
if command -v codesign >/dev/null 2>&1; then
    codesign --force --deep --sign - "$APP_DIR" >&2
fi

mkdir -p "$DMG_STAGE"
cp -R "$APP_DIR" "$DMG_STAGE/$APP_NAME"
ln -s /Applications "$DMG_STAGE/Applications"

hdiutil create \
    -volname "Baruch" \
    -srcfolder "$DMG_STAGE" \
    -ov \
    -format UDZO \
    "$DMG" >/dev/null

echo "$DMG"
