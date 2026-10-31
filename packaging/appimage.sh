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

# Bundle the official 7-Zip engine (preferred over anything in $PATH).
ENGINE_VERSION="${ENGINE_VERSION:-26.05}"
ENGINE_TAG="$(printf '%s' "$ENGINE_VERSION" | tr -d .)"
ENGINE_ARCH="${ENGINE_ARCH:-linux-x64}"
ENGINE_NAME="7z${ENGINE_TAG}-${ENGINE_ARCH}.tar.xz"
ENGINE_URL="${ENGINE_URL:-https://github.com/ip7z/7zip/releases/download/${ENGINE_VERSION}/${ENGINE_NAME}}"
ENGINE_TARBALL="${ENGINE_TARBALL:-$ROOT/dist/$ENGINE_NAME}"
if [ ! -f "$ENGINE_TARBALL" ]; then
    echo "==> fetching 7-Zip $ENGINE_VERSION engine"
    curl -fsSL --retry 3 -o "$ENGINE_TARBALL" "$ENGINE_URL"
fi
install -d "$APPDIR/usr/lib/7zipshell"
tar -xOf "$ENGINE_TARBALL" 7zz > "$APPDIR/usr/lib/7zipshell/7zz"
chmod 755 "$APPDIR/usr/lib/7zipshell/7zz"
echo "==> bundled engine: 7-Zip $ENGINE_VERSION"

OUTPUT="$ROOT/dist" linuxdeploy \
    --appdir "$APPDIR" \
    --executable "$APPDIR/usr/bin/7zipShell" \
    --desktop-file "$ROOT/packaging/7zipShell.desktop" \
    --icon-file "$ROOT/resources/7zipshell.svg" \
    --plugin qt \
    --output appimage

echo "AppImage created in $ROOT/dist"
