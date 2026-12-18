#!/usr/bin/env bash
# End-to-end check of the update chain against the live release (Gitee or GitHub):
# read the API, download SHA256SUMS and its signature, verify the
# Ed25519 signature with the embedded keys, download the .deb for this
# machine and compare its SHA-256, then read the package metadata.
#
# Needs network access to gitee.com or github.com.  The key-rotation drill does not
# need the network and runs in the normal test suite.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

cargo test -p zs-gui update::tests::live_release_chain_verifies -- --ignored --nocapture
