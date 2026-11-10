#!/bin/sh
# Installs the file manager integration of zipbox - exactly once.
#
# The old integration went wrong by ending up in two places at the same
# time (the system folder and the user folder), which registered every
# menu twice.  This script always clears both locations first and then
# installs to one of them: the system folder when running as root, the
# user folder otherwise.
#
#   sh packaging/shell/install.sh              install (or reinstall)
#   sh packaging/shell/install.sh --uninstall  remove every copy
#
# The Nautilus extension needs the file manager to be restarted to pick
# up the change ("nautilus -q" for GNOME Files).

set -e

HERE=$(cd "$(dirname "$0")" && pwd)
BINARY=${BINARY:-/usr/bin/zipbox}

SYSTEM_EXT=/usr/share/nautilus-python/extensions
USER_EXT=${XDG_DATA_HOME:-$HOME/.local/share}/nautilus-python/extensions
SYSTEM_MENU=/usr/share/kio/servicemenus
USER_MENU=${XDG_DATA_HOME:-$HOME/.local/share}/kio/servicemenus

# Every name the integration was ever installed under, old (7zipShell)
# and new (zipbox), so an upgrade leaves exactly one copy behind.
remove_all() {
    rm -f "$SYSTEM_EXT/zipbox.py" "$USER_EXT/zipbox.py" \
          "$SYSTEM_EXT/7zipshell.py" "$USER_EXT/7zipshell.py" \
          "$SYSTEM_EXT/nautilus_7zipshell.py" "$USER_EXT/nautilus_7zipshell.py" \
          "$SYSTEM_MENU/zipbox.desktop" "$USER_MENU/zipbox.desktop" \
          "$SYSTEM_MENU/zipbox-archives.desktop" "$USER_MENU/zipbox-archives.desktop" \
          "$SYSTEM_MENU/zipbox-files.desktop" "$USER_MENU/zipbox-files.desktop" \
          "$SYSTEM_MENU/7zipShell.desktop" "$USER_MENU/7zipShell.desktop" \
          "$SYSTEM_MENU/7zipShell-archives.desktop" "$USER_MENU/7zipShell-archives.desktop" \
          "$SYSTEM_MENU/7zipShell-files.desktop" "$USER_MENU/7zipShell-files.desktop"
}

if [ "$1" = "--uninstall" ]; then
    remove_all
    echo "zipbox: the file manager menus are removed."
    echo "zipbox: restart the file manager to drop them from view."
    exit 0
fi

if [ ! -x "$BINARY" ]; then
    echo "zipbox: $BINARY is not an executable." >&2
    echo "zipbox: install the program first, or set BINARY=/path/to/zipbox." >&2
    exit 1
fi

# One copy only: whatever is there goes first.
remove_all

if [ "$(id -u)" = "0" ]; then
    EXT=$SYSTEM_EXT
    MENU=$SYSTEM_MENU
else
    EXT=$USER_EXT
    MENU=$USER_MENU
fi

mkdir -p "$EXT" "$MENU"

sed "s|@BINARY@|$BINARY|g" "$HERE/dolphin/zipbox-archives.desktop" > "$MENU/zipbox-archives.desktop"
sed "s|@BINARY@|$BINARY|g" "$HERE/dolphin/zipbox-files.desktop" > "$MENU/zipbox-files.desktop"
install -m 644 "$HERE/nautilus-zipbox.py" "$EXT/zipbox.py"
chmod 644 "$MENU/zipbox-archives.desktop" "$MENU/zipbox-files.desktop"

# KDE reads the service menus through a cache.
if command -v kbuildsycoca6 >/dev/null 2>&1; then
    kbuildsycoca6 2>/dev/null || true
elif command -v kbuildsycoca5 >/dev/null 2>&1; then
    kbuildsycoca5 2>/dev/null || true
fi

echo "zipbox: menus installed to $MENU and $EXT (one copy)."
echo "zipbox: restart the file manager; for GNOME Files run: nautilus -q"
