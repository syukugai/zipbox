#!/usr/bin/env bash
# Builds a GTK AppImage of zipbox.
#
# Requirements:
#   * linuxdeploy and linuxdeploy-plugin-gtk in $PATH
#     https://github.com/linuxdeploy/linuxdeploy
#   * appimagetool in $PATH (or APPIMAGETOOL=/path)
#   * APPIMAGE_RUNTIME_FILE pointing at a type2 runtime
#     https://github.com/AppImage/type2-runtime/releases
#   * curl (or a cached 7-Zip tarball)
#
#   APPIMAGE_RUNTIME_FILE=/path/runtime-x86_64 ./packaging/appimage.sh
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
install -d "$APPDIR/usr/share/metainfo"
install -m 644 "$ROOT/packaging/com.github.syukugai.ZipBox.metainfo.xml" \
    "$APPDIR/usr/share/metainfo/com.github.syukugai.ZipBox.metainfo.xml"
install -d "$APPDIR/usr/share/doc/zipbox"
install -m 644 "$ROOT/docs/PRIVACY.md" \
    "$APPDIR/usr/share/doc/zipbox/PRIVACY.md"

# appimagetool wants a PNG in the AppDir root for .DirIcon; render the
# SVG when an SVG tool is installed.
if command -v rsvg-convert >/dev/null 2>&1; then
    rsvg-convert -w 256 -h 256 "$ROOT/resources/zipbox.svg" -o "$APPDIR/zipbox.png"
elif command -v inkscape >/dev/null 2>&1; then
    inkscape "$ROOT/resources/zipbox.svg" --export-type=png \
        --export-filename="$APPDIR/zipbox.png" \
        --export-width=256 --export-height=256 >/dev/null 2>&1 || true
elif command -v convert >/dev/null 2>&1; then
    convert -background none "$ROOT/resources/zipbox.svg" -resize 256x256 "$APPDIR/zipbox.png"
else
    echo "appimage: no SVG to PNG tool; appimagetool may reject .DirIcon" >&2
fi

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
ARCH="$ARCH" APPIMAGE_EXTRACT_AND_RUN=1 linuxdeploy \
    --appdir "$APPDIR" \
    --executable "$APPDIR/usr/bin/zipbox" \
    --desktop-file "$APPDIR/usr/share/applications/zipbox.desktop" \
    --icon-file "$APPDIR/usr/share/icons/hicolor/scalable/apps/zipbox.svg" \
    --plugin gtk

APPIMAGETOOL="${APPIMAGETOOL:-$(command -v appimagetool || true)}"
if [ -z "$APPIMAGETOOL" ]; then
    echo "appimage: appimagetool not found; set APPIMAGETOOL" >&2
    exit 1
fi
RUNTIME_FILE="${APPIMAGE_RUNTIME_FILE:-}"
if [ -z "$RUNTIME_FILE" ] || [ ! -f "$RUNTIME_FILE" ]; then
    echo "appimage: set APPIMAGE_RUNTIME_FILE to a type2 runtime" >&2
    echo "appimage: https://github.com/AppImage/type2-runtime/releases/download/continuous/runtime-x86_64" >&2
    exit 1
fi

target="$OUT/zipbox-$VERSION-$ARCH.AppImage"
echo "==> appimagetool"
APPIMAGE_EXTRACT_AND_RUN=1 ARCH="$ARCH" "$APPIMAGETOOL" \
    --no-appstream \
    --runtime-file "$RUNTIME_FILE" \
    "$APPDIR" "$target"

echo "AppImage: $target"
