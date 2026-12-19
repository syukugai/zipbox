#!/usr/bin/env bash
# Builds a .deb for the Rust zipbox.
#
# The binary is built here and packaged as-is; the engine is bundled, so
# the package works on a machine without a system-wide 7-Zip.
#
#   ./packaging/build-deb-rust.sh          # build and package
#   ENGINE_TARBALL=/path/to/7z....tar.xz   # reuse a downloaded engine
#   DEBVERSION=1.2.0-1                     # override the version
#
# Output: dist/zipbox_<version>_<arch>.deb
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

echo "==> zipbox $DEBVERSION ($ARCH)"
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
BIN="$ROOT/target/release/zipbox"
[ -x "$BIN" ] || { echo "error: $BIN not built" >&2; exit 1; }

# -- stage ---------------------------------------------------------------
echo "==> staging"
rm -rf "$STAGE"
mkdir -p "$STAGE/DEBIAN"
mkdir -p "$STAGE/usr/bin"
mkdir -p "$STAGE/usr/lib/zipbox"
mkdir -p "$STAGE/usr/share/applications"
mkdir -p "$STAGE/usr/share/icons/hicolor/scalable/apps"
mkdir -p "$STAGE/usr/share/doc/zipbox"
mkdir -p "$STAGE/usr/share/man/man1"

install -m 755 "$BIN" "$STAGE/usr/bin/zipbox"

# Bundled 7-Zip engine.
tar -xOf "$ENGINE_TARBALL" 7zz > "$STAGE/usr/lib/zipbox/7zz"
chmod 755 "$STAGE/usr/lib/zipbox/7zz"

install -m 644 "$ROOT/resources/zipbox.svg" \
    "$STAGE/usr/share/icons/hicolor/scalable/apps/zipbox.svg"

# Desktop entry: this is what registers the archive mime types so that
# double clicking an archive in the file manager opens zipbox.
sed 's|@BINARY@|/usr/bin/zipbox|g' \
    "$ROOT/packaging/zipbox.desktop" \
    > "$STAGE/usr/share/applications/zipbox.desktop"

# File manager menus: one copy, in the system folders only.  The install
# script packaged next to them clears both locations first, so a user
# copy of the old double install is cleaned up the first time the menu
# is rebuilt (and by `install.sh --uninstall`).
mkdir -p "$STAGE/usr/share/nautilus-python/extensions"
mkdir -p "$STAGE/usr/share/kio/servicemenus"
sed 's|@BINARY@|/usr/bin/zipbox|g' \
    "$ROOT/packaging/shell/nautilus-zipbox.py" \
    > "$STAGE/usr/share/nautilus-python/extensions/zipbox.py"
chmod 644 "$STAGE/usr/share/nautilus-python/extensions/zipbox.py"
sed 's|@BINARY@|/usr/bin/zipbox|g' \
    "$ROOT/packaging/shell/dolphin/zipbox-archives.desktop" \
    > "$STAGE/usr/share/kio/servicemenus/zipbox-archives.desktop"
sed 's|@BINARY@|/usr/bin/zipbox|g' \
    "$ROOT/packaging/shell/dolphin/zipbox-files.desktop" \
    > "$STAGE/usr/share/kio/servicemenus/zipbox-files.desktop"
chmod 644 "$STAGE/usr/share/kio/servicemenus/"*.desktop
install -m 755 "$ROOT/packaging/shell/install.sh" \
    "$STAGE/usr/share/doc/zipbox/install-file-manager-menus.sh"
# Restarts a running file manager so a new menu shows up at once; the
# postinst and postrm below carry their own copy of it.
install -m 755 "$ROOT/packaging/shell/refresh-file-managers.sh" \
    "$STAGE/usr/lib/zipbox/refresh-file-managers.sh"

gzip -9n -c "$ROOT/README.md" > "$STAGE/usr/share/doc/zipbox/README.md.gz"
gzip -9n -c "$ROOT/docs/PRIVACY.md" > "$STAGE/usr/share/doc/zipbox/PRIVACY.md.gz"
gzip -9n -c "$ROOT/packaging/zipbox.1" > "$STAGE/usr/share/man/man1/zipbox.1.gz"
install -m 644 "$ROOT/LICENSE" "$STAGE/usr/share/doc/zipbox/copyright"

# -- dependencies --------------------------------------------------------
# Everything the binary links against, resolved by dpkg.
# dpkg-shlibdeps needs a debian/control to work from, so give it one.
BUILD="$(dirname "$STAGE")"
mkdir -p "$BUILD/debian"
printf 'Source: zipbox\n\nPackage: zipbox\nArchitecture: any\n' \
    > "$BUILD/debian/control"
SHLIBS="$(cd "$BUILD" && \
          { dpkg-shlibdeps -O -e"$STAGE/usr/bin/zipbox" 2>/dev/null || true; } \
          | sed -n 's/^shlibs:Depends=//p')"
rm -rf "$BUILD/debian"
if [ -z "$SHLIBS" ]; then
    echo "warning: dpkg-shlibdeps found nothing; falling back to GTK4" >&2
    SHLIBS="libgtk-4-1"
fi

SIZE="$(du -sk --exclude=DEBIAN "$STAGE" | cut -f1)"

cat > "$STAGE/DEBIAN/control" <<EOF
Package: zipbox
Version: $DEBVERSION
Section: utils
Priority: optional
Architecture: $ARCH
Depends: $SHLIBS
Recommends: desktop-file-utils
Suggests: nautilus-python, zenity, dolphin
Conflicts: 7zipshell
Replaces: 7zipshell
Provides: 7zipshell
Installed-Size: $SIZE
Maintainer: syukugai <syukugai@hotmail.com>
Homepage: https://gitee.com/syukugai/zipbox
Description: 7-Zip File Manager clone for Linux (GTK edition)
 zipbox is a file manager modelled after the Windows 7-Zip File
 Manager.  It browses archives directly and uses the official 7-Zip
 command line tool (7zz) as its compression engine, bundled in
 /usr/lib/zipbox so no system-wide 7-Zip install is needed.
 .
 Written in Rust with GTK 4.  Opens and extracts encrypted 7z archives
 with an interactive password prompt.
EOF

# -- maintainer scripts --------------------------------------------------
# Refresh the desktop, mime and icon databases, then restart the file
# managers that are running so they read the new menus.  The refresh
# helper is copied in (not called from /usr/lib) because the postrm of a
# removed package can no longer read the files it is deleting.
REFRESH="$ROOT/packaging/shell/refresh-file-managers.sh"

refresh_body() {
    # Strip the shebang and the script's own exit; the caller adds both.
    sed -e '1{/^#!/d;}' -e '/^exit 0$/d' "$REFRESH"
}

emit_header() {
    echo '#!/bin/sh'
    echo '# Generated by packaging/build-deb-rust.sh; do not edit.'
    echo 'set -e'
    echo
}

emit_header >"$STAGE/DEBIAN/postinst"
cat >>"$STAGE/DEBIAN/postinst" <<'SCRIPT'
for database in "update-desktop-database -q /usr/share/applications" \
    "update-mime-database /usr/share/mime" \
    "gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor"; do
    program=${database%% *}
    command -v "$program" >/dev/null 2>&1 || continue
    # shellcheck disable=SC2086
    $database 2>/dev/null || true
done

# Make a running file manager pick up the new menus.
SCRIPT
refresh_body >>"$STAGE/DEBIAN/postinst"
echo 'exit 0' >>"$STAGE/DEBIAN/postinst"
chmod 755 "$STAGE/DEBIAN/postinst"

emit_header >"$STAGE/DEBIAN/postrm"
cat >>"$STAGE/DEBIAN/postrm" <<'SCRIPT'
# Drop the menus from a file manager that is still running.
SCRIPT
refresh_body >>"$STAGE/DEBIAN/postrm"
echo 'exit 0' >>"$STAGE/DEBIAN/postrm"
chmod 755 "$STAGE/DEBIAN/postrm"

# -- package -------------------------------------------------------------
mkdir -p "$OUT"
DEB="$OUT/zipbox_${DEBVERSION}_${ARCH}.deb"
dpkg-deb --root-owner-group --build "$STAGE" "$DEB"

echo
echo "==> $DEB"
dpkg-deb --info "$DEB" | sed -n '2,14p'
