#!/usr/bin/env bash
# Builds a snap of zipbox.
#
# The program is compiled here, the engine and the metadata are copied
# into a staging tree, and snapcraft turns that tree into a .snap.  The
# snapcraft.yaml in snap/ is copied along so that the project can also be
# built straight from the repository later.
#
#   ./packaging/build-snap.sh              # build and pack
#   ENGINE_TARBALL=/path/to/7z....tar.xz   # reuse a downloaded engine
#   NO_PACK=1 ./packaging/build-snap.sh    # stage only, no snapcraft run
#
# Output: dist/zipbox_<version>_<arch>.snap
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

VERSION="$(sed -n 's/^version = "\([0-9][^"]*\)"/\1/p' Cargo.toml | head -1)"
ARCH="$(dpkg --print-architecture)"
OUT="${OUT:-$ROOT/dist}"
PROJECT="${PROJECT:-$ROOT/build-snap}"
STAGE="$PROJECT/stage"

ENGINE_VERSION="${ENGINE_VERSION:-26.05}"
ENGINE_TAG="$(printf '%s' "$ENGINE_VERSION" | tr -d .)"
ENGINE_ARCH="${ENGINE_ARCH:-linux-x64}"
ENGINE_NAME="7z${ENGINE_TAG}-${ENGINE_ARCH}.tar.xz"
ENGINE_URL="${ENGINE_URL:-https://github.com/ip7z/7zip/releases/download/${ENGINE_VERSION}/${ENGINE_NAME}}"
ENGINE_TARBALL="${ENGINE_TARBALL:-$OUT/$ENGINE_NAME}"

echo "==> zipbox $VERSION ($ARCH)"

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
rm -rf "$PROJECT"
mkdir -p "$STAGE/usr/bin"
mkdir -p "$STAGE/usr/lib/zipbox"
mkdir -p "$STAGE/usr/share/applications"
mkdir -p "$STAGE/usr/share/icons/hicolor/scalable/apps"
mkdir -p "$STAGE/usr/share/metainfo"
mkdir -p "$STAGE/usr/share/man/man1"

install -m 755 "$BIN" "$STAGE/usr/bin/zipbox"

tar -xOf "$ENGINE_TARBALL" 7zz > "$STAGE/usr/lib/zipbox/7zz"
chmod 755 "$STAGE/usr/lib/zipbox/7zz"

install -m 644 "$ROOT/resources/zipbox.svg" \
    "$STAGE/usr/share/icons/hicolor/scalable/apps/zipbox.svg"

# Inside a snap the command is just `zipbox`: snapcraft puts the snap's
# bin folder on the PATH before the program starts.
sed 's|@BINARY@|zipbox|g' "$ROOT/packaging/zipbox.desktop" \
    > "$STAGE/usr/share/applications/zipbox.desktop"

install -m 644 "$ROOT/packaging/com.github.syukugai.ZipBox.metainfo.xml" \
    "$STAGE/usr/share/metainfo/com.github.syukugai.ZipBox.metainfo.xml"

install -m 644 "$ROOT/packaging/zipbox.1" \
    "$STAGE/usr/share/man/man1/zipbox.1"

mkdir -p "$STAGE/usr/share/doc/zipbox"
install -m 644 "$ROOT/docs/PRIVACY.md" \
    "$STAGE/usr/share/doc/zipbox/PRIVACY.md"

# -- snapcraft project ---------------------------------------------------
echo "==> snapcraft project"
cp -r "$ROOT/snap" "$PROJECT/snap"
sed -i "s|^version: .*|version: '$VERSION'|" "$PROJECT/snap/snapcraft.yaml"

if [ "${NO_PACK:-0}" = "1" ]; then
    echo "==> staged in $PROJECT (no pack)"
    exit 0
fi

command -v snapcraft >/dev/null || {
    echo "error: snapcraft not found; install it with" >&2
    echo "       sudo snap install snapcraft --classic" >&2
    exit 1
}

echo "==> snapcraft pack"
# snapcraft builds the project of the current directory; a directory
# given to `pack` would only be packed, and that needs meta/snap.yaml.
#
# The GNOME extension installs a command chain with `make`, which cannot
# write to the read-only /snap of the host: the build runs in LXD unless
# SNAPCRAFT_BUILD=host asks for the host itself.
# snapcraft refuses an output folder outside the project, so the snap is
# written next to it and moved afterwards.
if [ "${SNAPCRAFT_BUILD:-lxd}" = "host" ]; then
    (cd "$PROJECT" && snapcraft pack --destructive-mode)
elif sg lxd -c true 2>/dev/null; then
    # The group of a fresh login is enough; `sg` is what a shell started
    # before `usermod -aG lxd` needs.
    (cd "$PROJECT" && sg lxd -c "snapcraft pack --use-lxd")
else
    (cd "$PROJECT" && snapcraft pack --use-lxd)
fi
mkdir -p "$OUT"
mv "$PROJECT"/*.snap "$OUT"/
ls -l "$OUT"/*.snap
