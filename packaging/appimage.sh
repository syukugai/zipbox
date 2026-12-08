#!/usr/bin/env bash
# Builds a GTK AppImage of zipbox.
#
# Requirements:
#   * linuxdeploy and linuxdeploy-plugin-gtk in $PATH
#     https://github.com/linuxdeploy/linuxdeploy
#   * curl (or a cached 7-Zip tarball)
#
#   ./packaging/appimage.sh
#   ENGINE_TARBALL=/path/to/7z....tar.xz ./packaging/appimage.sh
#
# Output: dist/zipbox-<version>-x86_64.AppImage
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

VERSION="$(sed -n 's/^version = "\([0-9][^"]*\)"/\1/p' Cargo.toml | head -1)"
ARCH="${ARCH:-x86_64}"
BUILD="$ROOT/build-appimage"
APPDIR="$BUILD/AppDir"
OUT="$ROOT/dist"

command -v linuxdeploy >/dev/null || {
    echo "appimage: linuxdeploy not found in PATH" >&2
    echo "appimage: see https://github.com/linuxdeploy/linuxdeploy" >&2
    exit 1
}
if ! command -v linuxdeploy-plugin-gtk >/dev/null; then
    echo "appimage: linuxdeploy-plugin-gtk not found in PATH" >&2
    echo "appimage: the GTK plugin bundles GTK, GLib and the theme" >&2
    exit 1
fi

echo "==> cargo build --release"
cargo build -p zs-gui --release --locked
BIN="$ROOT/target/release/zipbox"
[ -x "$BIN" ] || { echo "appimage: $BIN is missing" >&2; exit 1; }

rm -rf "$APPDIR"
install -d "$APPDIR/usr/bin" \
    "$APPDIR/usr/lib/zipbox" \
    "$APPDIR/usr/share/applications" \
    "$APPDIR/usr/share/icons/hicolor/scalable/apps"
install -m 755 "$BIN" "$APPDIR/usr/bin/zipbox"
install -m 644 "$ROOT/resources/zipbox.svg" \
    "$APPDIR/usr/share/icons/hicolor/scalable/apps/zipbox.svg"
install -m 644 "$ROOT/packaging/zipbox.desktop" \
    "$APPDIR/usr/share/applications/zipbox.desktop"

# The official engine, newer than what distributions ship.
ENGINE_VERSION="${ENGINE_VERSION:-26.05}"
ENGINE_TAG="$(printf '%s' "$ENGINE_VERSION" | tr -d .)"
ENGINE_ARCH="${ENGINE_ARCH:-linux-x64}"
ENGINE_NAME="7z${ENGINE_TAG}-${ENGINE_ARCH}.tar.xz"
ENGINE_URL="${ENGINE_URL:-https://github.com/ip7z/7zip/releases/download/${ENGINE_VERSION}/${ENGINE_NAME}}"
ENGINE_TARBALL="${ENGINE_TARBALL:-$OUT/$ENGINE_NAME}"
if [ ! -f "$ENGINE_TARBALL" ]; then
    echo "==> fetching 7-Zip $ENGINE_VERSION engine"
    mkdir -p "$OUT"
    curl -fsSL --retry 3 -o "$ENGINE_TARBALL.part" "$ENGINE_URL"
    mv "$ENGINE_TARBALL.part" "$ENGINE_TARBALL"
fi
tar -xOf "$ENGINE_TARBALL" 7zz > "$APPDIR/usr/lib/zipbox/7zz"
chmod 755 "$APPDIR/usr/lib/zipbox/7zz"

mkdir -p "$OUT"
echo "==> linuxdeploy"
ARCH="$ARCH" OUTPUT="$OUT" APPIMAGE_EXTRACT_AND_RUN=1 linuxdeploy \
    --appdir "$APPDIR" \
    --executable "$APPDIR/usr/bin/zipbox" \
    --desktop-file "$APPDIR/usr/share/applications/zipbox.desktop" \
    --icon-file "$APPDIR/usr/share/icons/hicolor/scalable/apps/zipbox.svg" \
    --plugin gtk \
    --output appimage

# linuxdeploy names the file after the desktop entry; keep a versioned
# name so the release page has one unambiguous asset.
built="$(find "$OUT" -maxdepth 1 -name '*.AppImage' -newer "$BIN" | head -1)"
if [ -n "$built" ]; then
    target="$OUT/zipbox-$VERSION-$ARCH.AppImage"
    mv "$built" "$target"
    echo "AppImage: $target"
fi
