#!/usr/bin/env bash
# Build a Debian/Ubuntu/Pop!_OS package: target/debian/baruch_<version>_<arch>.deb
#
# The .deb only installs on systems whose glibc is at least as new as the build
# host's (dpkg-shlibdeps records the minimum libc6 version). Build on Ubuntu 22.04
# to cover Pop!_OS 22.04 and 24.04. CI does this in .github/workflows/release.yml.
#
# Usage: packaging/debian/build-deb.sh [--no-build]
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

PKG=baruch
APP_ID=io.github.timjonez.baruch
VERSION="$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)"
ARCH="$(dpkg --print-architecture)"
MAINTAINER="${DEB_MAINTAINER:-Tim Jones <timjonez@protonmail.com>}"
OUT_DIR="$ROOT/target/debian"
STAGE="$OUT_DIR/${PKG}_${VERSION}_${ARCH}"
DEB="$OUT_DIR/${PKG}_${VERSION}_${ARCH}.deb"

if [[ "${1:-}" != "--no-build" ]]; then
    BARUCH_PACKAGED=deb cargo build --release --locked -p baruch
fi

BIN="$ROOT/target/release/baruch"
[[ -x "$BIN" ]] || { echo "missing $BIN" >&2; exit 1; }
[[ -f data/baruch.sqlite.gz ]] || { echo "missing data/baruch.sqlite.gz" >&2; exit 1; }

rm -rf "$STAGE"
umask 022
mkdir -p "$STAGE/DEBIAN"
chmod 755 "$STAGE" "$STAGE/DEBIAN"

install -Dm755 "$BIN" "$STAGE/usr/bin/baruch"
strip --strip-unneeded "$STAGE/usr/bin/baruch"
install -Dm644 data/baruch.sqlite.gz "$STAGE/usr/share/baruch/baruch.sqlite.gz"
install -Dm644 "assets/$APP_ID.desktop" "$STAGE/usr/share/applications/$APP_ID.desktop"
for size in 256x256 512x512; do
    install -Dm644 "assets/icons/hicolor/$size/apps/$APP_ID.png" \
        "$STAGE/usr/share/icons/hicolor/$size/apps/$APP_ID.png"
done
install -Dm644 "assets/icons/hicolor/scalable/apps/$APP_ID-symbolic.svg" \
    "$STAGE/usr/share/icons/hicolor/scalable/apps/$APP_ID-symbolic.svg"

DOC="$STAGE/usr/share/doc/$PKG"
install -Dm644 packaging/debian/copyright "$DOC/copyright"
install -Dm644 data/README.md "$DOC/data-sources.md"
install -Dm644 crates/baruch/fonts/Literata-OFL.txt "$DOC/Literata-OFL.txt"
printf '%s (%s) unstable; urgency=medium\n\n  * Release %s.\n\n -- %s  %s\n' \
    "$PKG" "$VERSION" "$VERSION" "$MAINTAINER" "$(date -R)" \
    | gzip -9n > "$DOC/changelog.gz"
chmod 644 "$DOC/changelog.gz"

# Shared libraries linked at build time (libc6, libgcc-s1, ...). dpkg-shlibdeps
# insists on a debian/control in its working directory.
SHLIB_TMP="$(mktemp -d)"
trap 'rm -rf "$SHLIB_TMP"' EXIT
mkdir -p "$SHLIB_TMP/debian"
printf 'Source: %s\n\nPackage: %s\nArchitecture: any\n' "$PKG" "$PKG" > "$SHLIB_TMP/debian/control"
SHLIB_DEPS="$(cd "$SHLIB_TMP" && dpkg-shlibdeps -O "$STAGE/usr/bin/baruch" 2>/dev/null \
    | sed -n 's/^shlibs:Depends=//p')"

# winit and wgpu dlopen() these at runtime, so dpkg-shlibdeps cannot see them.
RUNTIME_DEPS="libxkbcommon0, libwayland-client0 | libx11-6, libxkbcommon-x11-0, libx11-xcb1, libxcursor1, libxi6, libxrandr2, libvulkan1"

INSTALLED_KB="$(du -sk --exclude=DEBIAN "$STAGE" | cut -f1)"

cat > "$STAGE/DEBIAN/control" <<EOF
Package: $PKG
Version: $VERSION
Architecture: $ARCH
Maintainer: $MAINTAINER
Installed-Size: $INSTALLED_KB
Depends: ${SHLIB_DEPS:+$SHLIB_DEPS, }$RUNTIME_DEPS
Recommends: mesa-vulkan-drivers, xdg-utils
Section: text
Priority: optional
Homepage: https://github.com/timjonez/bible-app
Description: King James Bible reader with an offline study library
 Baruch is a native reader for the King James Bible with a local library of
 public-domain commentary, lexicons, dictionaries, and topical works:
 Matthew Henry, the Treasury of Scripture Knowledge, Strong's numbers,
 Brown-Driver-Briggs, Thayer, Webster's 1828, and more.
 .
 The library ships compressed in /usr/share/baruch and is unpacked to
 ~/.local/share/baruch on first launch.
EOF

dpkg-deb --root-owner-group -Zxz --build "$STAGE" "$DEB" >/dev/null
echo "$DEB"
