#!/usr/bin/env bash
# Build an Ubuntu .deb for 7zipShell.
#
# Run on Ubuntu 24.04 (or inside the ubuntu:24.04 container used by
# packaging/build-deb.sh) with the build dependencies installed:
#
#   sudo apt install build-essential cmake qt6-base-dev qt6-tools-dev \
#                    qt6-l10n-tools dpkg-dev fakeroot
#
# Output: dist/7zipshell_<version>_<arch>.deb
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
VERSION="${VERSION:-$(sed -n 's/^project(7zipShell VERSION \([0-9][^ ]*\).*/\1/p' "$ROOT/CMakeLists.txt")}"
DEBVERSION="${DEBVERSION:-${VERSION}-1}"
ARCH="${ARCH:-$(dpkg --print-architecture)}"
BUILD="${BUILD_DIR:-$ROOT/build-deb}"
STAGE="$BUILD/stage"
OUT="${OUT:-$ROOT/dist}"

if [ -z "$VERSION" ]; then
    echo "error: cannot determine the project version" >&2
    exit 1
fi

echo "==> 7zipShell $DEBVERSION ($ARCH)"
rm -rf "$BUILD"
mkdir -p "$STAGE" "$OUT"

# -- build ------------------------------------------------------------------
cmake -S "$ROOT" -B "$BUILD" \
      -DCMAKE_BUILD_TYPE=Release \
      -DCMAKE_INSTALL_PREFIX=/usr
cmake --build "$BUILD" -j"$(nproc)"
ctest --test-dir "$BUILD" --output-on-failure

# -- stage ------------------------------------------------------------------
DESTDIR="$STAGE" cmake --install "$BUILD"

# Bundled 7-Zip engine (see packaging/build-deb.sh).  It is preferred over
# whatever is in $PATH, so the shipped version is the one that runs.
EXTRA_DEPS=""
if [ -n "${ENGINE_TARBALL:-}" ] && [ -s "$ENGINE_TARBALL" ]; then
    echo "==> bundling 7-Zip engine ${ENGINE_VERSION:-} from $ENGINE_TARBALL"
    install -d "$STAGE/usr/lib/7zipshell"
    tar -xOf "$ENGINE_TARBALL" 7zz > "$STAGE/usr/lib/7zipshell/7zz"
    chmod 755 "$STAGE/usr/lib/7zipshell/7zz"
    install -m 644 "$ROOT/LICENSE" "$STAGE/usr/lib/7zipshell/LICENSE.7zip" || true
else
    echo "==> no engine tarball, depending on the system 7zip package"
    EXTRA_DEPS=", 7zip"
fi

# System-wide file-manager integration (the per-user installer in
# /usr/share/7zipShell/packaging stays available for other setups).
install -d "$STAGE/usr/share/nautilus-python/extensions"
sed -e 's|@BINARY@|/usr/bin/7zipShell|g' -e 's|@LIBDIR@||g' \
    "$ROOT/packaging/integration/nautilus/nautilus_7zipshell.py" \
    > "$STAGE/usr/share/nautilus-python/extensions/nautilus_7zipshell.py"

install -d "$STAGE/usr/share/kio/servicemenus"
sed 's|@BINARY@|/usr/bin/7zipShell|g' \
    "$ROOT/packaging/integration/dolphin/7zipShell.desktop" \
    > "$STAGE/usr/share/kio/servicemenus/7zipShell.desktop"

install -d "$STAGE/usr/share/doc/7zipshell"
install -m 644 "$ROOT/README.md" "$STAGE/usr/share/doc/7zipshell/README.md"
install -m 644 "$ROOT/LICENSE" "$STAGE/usr/share/doc/7zipshell/copyright"
gzip -9n -c "$ROOT/README.md" > "$STAGE/usr/share/doc/7zipshell/README.md.gz"
rm -f "$STAGE/usr/share/doc/7zipshell/README.md"

# -- control data -----------------------------------------------------------
install -d "$STAGE/DEBIAN"
install -m 755 "$ROOT/packaging/deb/postinst" "$STAGE/DEBIAN/postinst"
install -m 755 "$ROOT/packaging/deb/postrm" "$STAGE/DEBIAN/postrm"

# Let dpkg compute the shared-library dependencies of the staged binary.
mkdir -p "$BUILD/debian"
printf 'Source: 7zipshell\n\nPackage: 7zipshell\nArchitecture: any\n' \
    > "$BUILD/debian/control"
SHLIBS="$(cd "$BUILD" && dpkg-shlibdeps -O -e"$STAGE/usr/bin/7zipShell" 2>/dev/null \
          | sed -n 's/^shlibs:Depends=//p')"
if [ -z "$SHLIBS" ]; then
    echo "error: dpkg-shlibdeps produced no dependencies" >&2
    exit 1
fi
rm -rf "$BUILD/debian"

SIZE="$(du -sk --exclude=DEBIAN "$STAGE" | cut -f1)"

sed -e "s|@VERSION@|$DEBVERSION|g" \
    -e "s|@ARCH@|$ARCH|g" \
    -e "s|@SHLIBS@|$SHLIBS|g" \
    -e "s|@EXTRA_DEPS@|$EXTRA_DEPS|g" \
    -e "s|@SIZE@|$SIZE|g" \
    "$ROOT/packaging/deb/control.in" > "$STAGE/DEBIAN/control"

# -- package ----------------------------------------------------------------
DEB="$OUT/7zipshell_${DEBVERSION}_${ARCH}.deb"
dpkg-deb --root-owner-group --build "$STAGE" "$DEB"

echo
echo "==> $DEB"
dpkg-deb --info "$DEB"
