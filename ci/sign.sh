#!/usr/bin/env bash
# Signs dist/SHA256SUMS with the release Ed25519 key.
#
#   bash ci/sign.sh                    # dist/
#   ZIPBOX_SIGNING_KEY=/path/key.pem bash ci/sign.sh
#
# The private key stays outside the repository.  The matching public key
# is embedded in crates/zs-gui/src/update.rs (RELEASE_KEYS).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIR="${1:-$ROOT/dist}"
cd "$DIR"

if [ ! -f SHA256SUMS ]; then
    echo "sign: SHA256SUMS is missing; run ci/checksums.sh first" >&2
    exit 1
fi

KEY="${ZIPBOX_SIGNING_KEY:-$HOME/.config/zipbox/release-signing/ed25519.pem}"
PUB="${ZIPBOX_SIGNING_PUB:-$(dirname "$KEY")/ed25519.pub.pem}"
if [ ! -f "$KEY" ]; then
    echo "sign: no private key at $KEY" >&2
    echo "sign: set ZIPBOX_SIGNING_KEY or create one with:" >&2
    echo "  openssl genpkey -algorithm ED25519 -out \"$KEY\"" >&2
    echo "  openssl pkey -in \"$KEY\" -pubout -out \"$PUB\"" >&2
    exit 1
fi

openssl pkeyutl -sign -inkey "$KEY" -rawin -in SHA256SUMS -out SHA256SUMS.sig
openssl pkeyutl -verify -pubin -inkey "$PUB" -rawin -in SHA256SUMS -sigfile SHA256SUMS.sig
chmod 644 SHA256SUMS.sig
ls -l SHA256SUMS SHA256SUMS.sig
