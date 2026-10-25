#!/usr/bin/env bash
# Build an AppImage of 7zipShell.
#
# Requirements:
#   * Qt 6 built/installed somewhere (set CMAKE_PREFIX_PATH)
#   * linuxdeploy + linuxdeploy-plugin-qt in $PATH
#     https://github.com/linuxdeploy/linuxdeploy
#
# Output: dist/7zipShell-x86_64.AppImage
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BUILD_DIR="$ROOT/build-appimage"
APPDIR="$BUILD_DIR/AppDir"
QT_PREFIX="${CMAKE_PREFIX_PATH:-$HOME/Qt/6.8.3/gcc_64}"

command -v linuxdeploy >/dev/null || {
    echo "linuxdeploy not found in PATH" >&2
    exit 1
}

export PATH="$QT_PREFIX/bin:$PATH"
export CMAKE_PREFIX_PATH="$QT_PREFIX"

cmake -S "$ROOT" -B "$BUILD_DIR" \
      -DCMAKE_BUILD_TYPE=Release \
      -DCMAKE_INSTALL_PREFIX=/usr
cmake --build "$BUILD_DIR" -j"$(nproc)"
DESTDIR="$APPDIR" cmake --install "$BUILD_DIR"

mkdir -p "$ROOT/dist"
OUTPUT="$ROOT/dist" linuxdeploy \
    --appdir "$APPDIR" \
    --executable "$APPDIR/usr/bin/7zipShell" \
    --desktop-file "$ROOT/packaging/7zipShell.desktop" \
    --icon-file "$ROOT/resources/7zipshell.svg" \
    --plugin qt \
    --output appimage

echo "AppImage created in $ROOT/dist"
