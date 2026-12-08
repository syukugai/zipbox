#!/usr/bin/env bash
# Publishes the .deb files in dist/ into a small APT repository.
#
#   bash ci/deb-repo.sh                  # build-deb/repo
#   REPO=~/public_html/zipbox bash ci/deb-repo.sh
#
# One of reprepro or aptly must be installed.  Signing the Release file
# is left to the tool's own configuration: apt refuses an unsigned
# repository unless [trusted=yes] is used.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIST="${1:-$ROOT/dist}"
REPO="${REPO:-$ROOT/build-deb/repo}"
CODENAME="${CODENAME:-stable}"
ORIGIN="${ORIGIN:-zipbox}"

if ! ls "$DIST"/zipbox_*.deb >/dev/null 2>&1; then
    echo "deb-repo: no zipbox_*.deb in $DIST" >&2
    exit 1
fi

if command -v reprepro >/dev/null 2>&1; then
    mkdir -p "$REPO/conf"
    if [ ! -f "$REPO/conf/distributions" ]; then
        cat > "$REPO/conf/distributions" <<EOF
Origin: $ORIGIN
Label: $ORIGIN
Codename: $CODENAME
Architectures: amd64 arm64
Components: main
Description: $ORIGIN packages
EOF
    fi
    for package in "$DIST"/zipbox_*.deb; do
        reprepro --basedir "$REPO" includedeb "$CODENAME" "$package"
    done
    echo "deb-repo: reprepro repository at $REPO"
    echo "deb-repo: add  deb [trusted=yes] file://$REPO $CODENAME main"
elif command -v aptly >/dev/null 2>&1; then
    mkdir -p "$REPO"
    export APTLY_ROOT_DIR="$REPO"
    aptly repo create -distribution="$CODENAME" -component=main "$ORIGIN" || true
    aptly repo add "$ORIGIN" "$DIST"/zipbox_*.deb
    aptly publish repo -architectures=amd64 "$ORIGIN"
    echo "deb-repo: aptly repository at $REPO/public"
else
    echo "deb-repo: install reprepro or aptly first" >&2
    echo "deb-repo:   sudo apt install reprepro" >&2
    echo "deb-repo:   sudo apt install aptly" >&2
    exit 2
fi
