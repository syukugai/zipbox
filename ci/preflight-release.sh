#!/usr/bin/env bash
# Checks a release folder before it is uploaded.
#
#   bash ci/preflight-release.sh                 # dist/
#   bash ci/preflight-release.sh dist/release-2.6.0
#
# The updater installs nothing without a signed checksum table, so a
# release that lost SHA256SUMS or SHA256SUMS.sig is broken even though
# the packages themselves are fine.  This catches that before the upload,
# and re-checks every file the table lists.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIR="${1:-$ROOT/dist}"
cd "$DIR"

PUB="${ZIPBOX_SIGNING_PUB:-$HOME/.config/zipbox/release-signing/ed25519.pub.pem}"

if [ ! -f SHA256SUMS ]; then
    echo "preflight: SHA256SUMS is missing; run ci/checksums.sh first" >&2
    exit 1
fi
if [ ! -f SHA256SUMS.sig ]; then
    echo "preflight: SHA256SUMS.sig is missing; run ci/sign.sh first" >&2
    exit 1
fi
if [ ! -f "$PUB" ]; then
    echo "preflight: no public key at $PUB" >&2
    echo "preflight: set ZIPBOX_SIGNING_PUB to the key that matches the signature" >&2
    exit 1
fi

echo "==> signature"
openssl pkeyutl -verify -pubin -inkey "$PUB" -rawin -in SHA256SUMS -sigfile SHA256SUMS.sig

echo "==> hashes"
sha256sum -c SHA256SUMS

echo "preflight: $(pwd) is signed and complete"
