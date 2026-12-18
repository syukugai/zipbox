#!/usr/bin/env bash
# Runs the GUI smoke test on a headless X server.
#
#   bash ci/gui-smoke.sh
#   ZIPBOX_SKIP_BUILD=1 bash ci/gui-smoke.sh   # reuse target/release/zipbox
#
# Requirements: xvfb, dbus-x11, python3-gi, gir1.2-atspi-2.0, at-spi2-core, and
# optionally ffmpeg + python3-pil for the screenshot check and
# gnome-keyring to avoid the portal's 25 second timeout.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

BIN="${ZIPBOX_BIN:-$ROOT/target/release/zipbox}"
ARTIFACTS="${ZIPBOX_SMOKE_ARTIFACTS:-$ROOT/target/gui-smoke}"
PYTHON="${ZIPBOX_PYTHON:-/usr/bin/python3}"

if [ "${ZIPBOX_SKIP_BUILD:-0}" != "1" ]; then
    echo "==> cargo build -p zs-gui --release"
    cargo build -p zs-gui --release --locked
fi

if [ ! -x "$BIN" ]; then
    echo "gui-smoke: $BIN is missing" >&2
    exit 2
fi

for tool in xvfb-run dbus-run-session; do
    if ! command -v "$tool" >/dev/null 2>&1; then
        echo "gui-smoke: $tool is missing (install xvfb and dbus-x11)" >&2
        exit 2
    fi
done

if ! "$PYTHON" -c 'import gi; gi.require_version("Atspi", "2.0"); from gi.repository import Atspi' 2>/dev/null; then
    echo "gui-smoke: $PYTHON cannot import Atspi" >&2
    echo "gui-smoke: install python3-gi and gir1.2-atspi-2.0" >&2
    exit 2
fi

if [ ! -f /usr/share/dbus-1/services/org.a11y.Bus.service ] \
    && [ ! -f /usr/local/share/dbus-1/services/org.a11y.Bus.service ]; then
    echo "gui-smoke: org.a11y.Bus is missing (install at-spi2-core)" >&2
    exit 2
fi

mkdir -p "$ARTIFACTS"

exec xvfb-run -a -s "-screen 0 1280x800x24" \
    dbus-run-session -- "$PYTHON" "$ROOT/tests/gui/smoke.py" \
    --binary "$BIN" \
    --artifacts "$ARTIFACTS" \
    "$@"
