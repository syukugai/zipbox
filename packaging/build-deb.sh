#!/usr/bin/env bash
# Build an Ubuntu .deb for 7zipShell.
#
# By default the build runs in a clean ubuntu:24.04 container, so the host
# only needs Docker (no Qt development packages).
#
#   ./packaging/build-deb.sh              # container build (recommended)
#   ./packaging/build-deb.sh --native     # build on this machine
#   IMAGE=ubuntu:24.04 ./packaging/build-deb.sh
#   APT_MIRROR= ./packaging/build-deb.sh  # use the stock archive.ubuntu.com
#
# The image must match the target release (it decides the Qt6 and glibc the
# package links against).  APT_MIRROR defaults to a mirror that is usually
# much faster than archive.ubuntu.com from China; set it to any Ubuntu mirror
# root URL, or leave it empty to keep the image's own sources.
#
# Output: dist/7zipshell_<version>_<arch>.deb
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
IMAGE="${IMAGE:-ubuntu:24.04}"
APT_MIRROR="${APT_MIRROR-http://mirrors.aliyun.com/ubuntu}"

# 7-Zip engine bundled into the package.  The Ubuntu "7zip" package is
# several major releases behind (and 26.x fixes CVEs), so the official
# 7zz binary is shipped and preferred over anything in $PATH.
ENGINE_VERSION="${ENGINE_VERSION:-26.05}"
ENGINE_TAG="$(printf '%s' "$ENGINE_VERSION" | tr -d .)"
ENGINE_ARCH="${ENGINE_ARCH:-linux-x64}"
ENGINE_NAME="7z${ENGINE_TAG}-${ENGINE_ARCH}.tar.xz"
ENGINE_URL="${ENGINE_URL:-https://github.com/ip7z/7zip/releases/download/${ENGINE_VERSION}/${ENGINE_NAME}}"
ENGINE_TARBALL="${ENGINE_TARBALL:-$ROOT/dist/$ENGINE_NAME}"

if [ "${1:-}" = "--native" ]; then
    exec "$ROOT/packaging/deb/build.sh"
fi

command -v docker >/dev/null || {
    echo "error: docker not found (use --native to build locally)" >&2
    exit 1
}

mkdir -p "$ROOT/dist"

if [ ! -f "$ENGINE_TARBALL" ]; then
    echo "==> fetching 7-Zip $ENGINE_VERSION engine ($ENGINE_NAME)"
    curl -fsSL --retry 3 -o "$ENGINE_TARBALL.part" "$ENGINE_URL"
    mv "$ENGINE_TARBALL.part" "$ENGINE_TARBALL"
fi
if [ ! -s "$ENGINE_TARBALL" ]; then
    echo "error: engine tarball missing or empty: $ENGINE_TARBALL" >&2
    echo "       set ENGINE_TARBALL=/path/to/$ENGINE_NAME to use a local copy" >&2
    exit 1
fi
echo "==> bundled engine: $ENGINE_TARBALL"

echo "==> building in $IMAGE (apt mirror: ${APT_MIRROR:-default})"
docker run --rm \
    -v "$ROOT:/src:ro" \
    -v "$ROOT/dist:/out" \
    -e VERSION="${VERSION:-}" \
    -e DEBVERSION="${DEBVERSION:-}" \
    -e APT_MIRROR="$APT_MIRROR" \
    -e BUILD_DIR=/tmp/build-deb \
    -e OUT=/out \
    -e ENGINE_TARBALL="/out/$ENGINE_NAME" \
    -e ENGINE_VERSION="$ENGINE_VERSION" \
    "$IMAGE" bash -ec '
        export DEBIAN_FRONTEND=noninteractive
        if [ -n "${APT_MIRROR:-}" ]; then
            for f in /etc/apt/sources.list /etc/apt/sources.list.d/*.sources; do
                [ -f "$f" ] || continue
                sed -i -E "s#https?://(archive|security|ports)\.ubuntu\.com/ubuntu#${APT_MIRROR}#g" "$f"
            done
            echo "==> apt sources -> $APT_MIRROR"
        fi
        apt-get update -qq
        apt-get install -y -qq --no-install-recommends \
            build-essential cmake qt6-base-dev qt6-tools-dev qt6-l10n-tools \
            dpkg-dev 7zip libxcb-cursor0 libqt6svg6 >/dev/null
        bash /src/packaging/deb/build.sh
        chown -R '"$(id -u):$(id -g)"' /out
    '

echo
echo "done:"
ls -lh "$ROOT/dist"/*.deb
