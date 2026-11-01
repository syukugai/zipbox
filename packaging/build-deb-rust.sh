#!/usr/bin/env bash
# Builds a .deb for the Rust 7zipShell.
#
# The binary is built here and packaged as-is; the engine is bundled, so
# the package works on a machine without a system-wide 7-Zip.
#
#   ./packaging/build-deb-rust.sh          # build and package
#   ENGINE_TARBALL=/path/to/7z....tar.xz   # reuse a downloaded engine
#   DEBVERSION=1.2.0-1                     # override the version
#
# Output: dist/7zipshell_<version>_<arch>.deb
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

VERSION="$(sed -n 's/^version = "\([0-9][^"]*\)"/\1/p' Cargo.toml | head -1)"
DEBVERSION="${DEBVERSION:-${VERSION}-1}"
ARCH="$(dpkg --print-architecture)"
OUT="${OUT:-$ROOT/dist}"
STAGE="${STAGE:-$ROOT/build-deb-rust/stage}"

# The bundled engine: 7-Zip 26.x, newer than anything a distribution ships.
ENGINE_VERSION="${ENGINE_VERSION:-26.05}"
ENGINE_TAG="$(printf '%s' "$ENGINE_VERSION" | tr -d .)"
ENGINE_ARCH="${ENGINE_ARCH:-linux-x64}"
ENGINE_NAME="7z${ENGINE_TAG}-${ENGINE_ARCH}.tar.xz"
ENGINE_URL="${ENGINE_URL:-https://github.com/ip7z/7zip/releases/download/${ENGINE_VERSION}/${ENGINE_NAME}}"
ENGINE_TARBALL="${ENGINE_TARBALL:-$OUT/$ENGINE_NAME}"

echo "==> 7zipShell $DEBVERSION ($ARCH)"
command -v cargo >/dev/null || { echo "error: cargo not found" >&2; exit 1; }

# -- engine --------------------------------------------------------------
if [ ! -f "$ENGINE_TARBALL" ]; then
    echo "==> fetching 7-Zip $ENGINE_VERSION engine"
    mkdir -p "$OUT"
    curl -fsSL --retry 3 -o "$ENGINE_TARBALL.part" "$ENGINE_URL"
    mv "$ENGINE_TARBALL.part" "$ENGINE_TARBALL"
fi

# -- build ---------------------------------------------------------------
echo "==> cargo build --release"
cargo build -p zs-gui --release
BIN="$ROOT/target/release/7zipShell"
[ -x "$BIN" ] || { echo "error: $BIN not built" >&2; exit 1; }

# -- stage ---------------------------------------------------------------
echo "==> staging"
rm -rf "$STAGE"
mkdir -p "$STAGE/DEBIAN"
mkdir -p "$STAGE/usr/bin"
mkdir -p "$STAGE/usr/lib/7zipshell"
mkdir -p "$STAGE/usr/share/applications"
mkdir -p "$STAGE/usr/share/icons/hicolor/scalable/apps"
mkdir -p "$STAGE/usr/share/doc/7zipshell"

install -m 755 "$BIN" "$STAGE/usr/bin/7zipShell"

# Bundled 7-Zip engine.
tar -xOf "$ENGINE_TARBALL" 7zz > "$STAGE/usr/lib/7zipshell/7zz"
chmod 755 "$STAGE/usr/lib/7zipshell/7zz"

install -m 644 "$ROOT/resources/7zipshell.svg" \
    "$STAGE/usr/share/icons/hicolor/scalable/apps/7zipShell.svg"

# Desktop entry: this is what registers the archive mime types so that
# double clicking an archive in the file manager opens 7zipShell.
sed 's|@BINARY@|/usr/bin/7zipShell|g' \
    "$ROOT/packaging/7zipShell.desktop" \
    > "$STAGE/usr/share/applications/7zipShell.desktop"

# File manager menus: one copy, in the system folders only.  The install
# script packaged next to them clears both locations first, so a user
# copy of the old double install is cleaned up the first time the menu
# is rebuilt (and by `install.sh --uninstall`).
mkdir -p "$STAGE/usr/share/nautilus-python/extensions"
mkdir -p "$STAGE/usr/share/kio/servicemenus"
install -m 644 "$ROOT/packaging/shell/nautilus-7zipshell.py" \
    "$STAGE/usr/share/nautilus-python/extensions/7zipshell.py"
sed 's|@BINARY@|/usr/bin/7zipShell|g' \
    "$ROOT/packaging/shell/dolphin/7zipShell-archives.desktop" \
    > "$STAGE/usr/share/kio/servicemenus/7zipShell-archives.desktop"
sed 's|@BINARY@|/usr/bin/7zipShell|g' \
    "$ROOT/packaging/shell/dolphin/7zipShell-files.desktop" \
    > "$STAGE/usr/share/kio/servicemenus/7zipShell-files.desktop"
chmod 644 "$STAGE/usr/share/kio/servicemenus/"*.desktop
install -m 755 "$ROOT/packaging/shell/install.sh" \
    "$STAGE/usr/share/doc/7zipshell/install-file-manager-menus.sh"

gzip -9n -c "$ROOT/README.md" > "$STAGE/usr/share/doc/7zipshell/README.md.gz"
install -m 644 "$ROOT/LICENSE" "$STAGE/usr/share/doc/7zipshell/copyright"

# -- dependencies --------------------------------------------------------
# Everything the binary links against, resolved by dpkg.
# dpkg-shlibdeps needs a debian/control to work from, so give it one.
BUILD="$(dirname "$STAGE")"
mkdir -p "$BUILD/debian"
printf 'Source: 7zipshell\n\nPackage: 7zipshell\nArchitecture: any\n' \
    > "$BUILD/debian/control"
SHLIBS="$(cd "$BUILD" && \
          { dpkg-shlibdeps -O -e"$STAGE/usr/bin/7zipShell" 2>/dev/null || true; } \
          | sed -n 's/^shlibs:Depends=//p')"
rm -rf "$BUILD/debian"
if [ -z "$SHLIBS" ]; then
    echo "warning: dpkg-shlibdeps found nothing; falling back to GTK4" >&2
    SHLIBS="libgtk-4-1"
fi

SIZE="$(du -sk --exclude=DEBIAN "$STAGE" | cut -f1)"

cat > "$STAGE/DEBIAN/control" <<EOF
Package: 7zipshell
Version: $DEBVERSION
Section: utils
Priority: optional
Architecture: $ARCH
Depends: $SHLIBS
Recommends: desktop-file-utils
Suggests: nautilus-python, zenity, dolphin
Installed-Size: $SIZE
Maintainer: syukugai <syukugai@hotmail.com>
Homepage: https://gitee.com/syukugai/7zipShell
Description: 7-Zip File Manager clone for Linux (GTK edition)
 7zipShell is a file manager modelled after the Windows 7-Zip File
 Manager.  It browses archives directly and uses the official 7-Zip
 command line tool (7zz) as its compression engine, bundled in
 /usr/lib/7zipshell so no system-wide 7-Zip install is needed.
 .
 Written in Rust with GTK 4.  Opens and extracts encrypted 7z archives
 with an interactive password prompt.
EOF

# Refresh the desktop and mime databases on install and removal.
for script in postinst postrm; do
    cat > "$STAGE/DEBIAN/$script" <<SCRIPT
#!/bin/sh
set -e
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database -q /usr/share/applications 2>/dev/null || true
fi
if command -v update-mime-database >/dev/null 2>&1; then
    update-mime-database /usr/share/mime 2>/dev/null || true
fi
exit 0
SCRIPT
    chmod 755 "$STAGE/DEBIAN/$script"
done

# -- package -------------------------------------------------------------
mkdir -p "$OUT"
DEB="$OUT/7zipshell_${DEBVERSION}_${ARCH}.deb"
dpkg-deb --root-owner-group --build "$STAGE" "$DEB"

echo
echo "==> $DEB"
dpkg-deb --info "$DEB" | sed -n '2,14p'
