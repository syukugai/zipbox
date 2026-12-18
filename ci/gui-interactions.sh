#!/usr/bin/env bash
# Interaction tests: inner-archive password prompt and missing-volume
# dialog.  Run after `ci/gui-smoke.sh` or on its own.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

BIN="${ZIPBOX_BIN:-$ROOT/target/release/zipbox}"
PYTHON="${ZIPBOX_PYTHON:-/usr/bin/python3}"

if [ "${ZIPBOX_SKIP_BUILD:-0}" != "1" ]; then
    cargo build -p zs-gui --release --locked
fi
if [ ! -x "$BIN" ]; then
    echo "gui-interactions: $BIN is missing" >&2
    exit 2
fi
for tool in xvfb-run dbus-run-session; do
    command -v "$tool" >/dev/null || {
        echo "gui-interactions: $tool is missing" >&2
        exit 2
    }
done
"$PYTHON" -c 'import gi; gi.require_version("Atspi", "2.0"); from gi.repository import Atspi' 2>/dev/null || {
    echo "gui-interactions: $PYTHON cannot import Atspi" >&2
    exit 2
}
if [ ! -f /usr/share/dbus-1/services/org.a11y.Bus.service ] \
    && [ ! -f /usr/local/share/dbus-1/services/org.a11y.Bus.service ]; then
    echo "gui-interactions: org.a11y.Bus is missing (install at-spi2-core)" >&2
    exit 2
fi

exec xvfb-run -a -s "-screen 0 1280x800x24" \
    dbus-run-session -- "$PYTHON" "$ROOT/tests/gui/interactions.py" \
    --binary "$BIN" "$@"
