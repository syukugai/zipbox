#!/usr/bin/env bash
# Runs everything CI must pass: formatting, lints, tests, metadata and
# the release build.  Packaging is opt-in because it downloads the 7-Zip
# engine:
#
#   bash ci/check.sh              # checks only
#   PACKAGE=1 bash ci/check.sh    # checks + .deb + snap
#
# The same script runs locally and on Gitee Go / GitHub Actions.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

section() {
    printf '\n==> %s\n' "$*"
}

section "cargo fmt"
cargo fmt --all -- --check

section "cargo clippy"
cargo clippy --workspace --all-targets --locked -- -D warnings

section "cargo test"
cargo test --workspace --locked

section "metadata"
if command -v appstreamcli >/dev/null 2>&1; then
    appstreamcli validate --no-net \
        packaging/com.github.syukugai.ZipBox.metainfo.xml
else
    echo "appstreamcli not installed, AppStream validation skipped"
fi

if command -v desktop-file-validate >/dev/null 2>&1; then
    desktop-file-validate packaging/zipbox.desktop
else
    echo "desktop-file-validate not installed, desktop entry skipped"
fi

if command -v groff >/dev/null 2>&1; then
    groff -man -Tutf8 -ww -z packaging/zipbox.1
else
    echo "groff not installed, man page check skipped"
fi

section "cargo build --release"
cargo build -p zs-gui --release --locked

if [ "${PACKAGE:-0}" = "1" ]; then
    section "package .deb"
    bash packaging/build-deb-rust.sh
    section "package snap"
    bash packaging/build-snap.sh
fi

printf '\nAll checks passed.\n'
