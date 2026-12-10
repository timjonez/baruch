#!/usr/bin/env bash
# Build an Arch Linux / Omarchy package from this checkout:
#   target/arch/baruch-<version>-1-<arch>.pkg.tar.zst
#
# Usage: packaging/arch/build-pkg.sh
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
cd "$ROOT"

PKG=baruch
VERSION="$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)"
ARCH="$(uname -m)"
OUT_DIR="$ROOT/target/arch"
STAGE="$OUT_DIR/build"

[[ -f data/baruch.sqlite.gz ]] || { echo "missing data/baruch.sqlite.gz" >&2; exit 1; }
command -v makepkg >/dev/null || { echo "makepkg not found (run this on Arch Linux / Omarchy)" >&2; exit 1; }

rm -rf "$STAGE"
mkdir -p "$STAGE" "$OUT_DIR"

# Package the local working tree as the source tarball expected by PKGBUILD so
# makepkg builds this exact checkout without fetching a published tag.
tar --exclude='./.git' \
    --exclude='./target' \
    --transform="s,^\.,${PKG}-${VERSION}," \
    -czf "$STAGE/${PKG}-${VERSION}.tar.gz" \
    .

sed "s/^pkgver=.*/pkgver=${VERSION}/" packaging/arch/PKGBUILD > "$STAGE/PKGBUILD"

(
    cd "$STAGE"
    PKGDEST="$OUT_DIR" \
    SRCDEST="$STAGE" \
    PKGEXT='.pkg.tar.zst' \
    makepkg --force --cleanbuild --clean >&2
)

PKG_FILE="$OUT_DIR/${PKG}-${VERSION}-1-${ARCH}.pkg.tar.zst"
[[ -f "$PKG_FILE" ]] || { echo "expected package not found: $PKG_FILE" >&2; exit 1; }
echo "$PKG_FILE"
