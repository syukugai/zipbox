#!/bin/sh
# Makes a running file manager pick up a menu that was just installed or
# removed, so the user does not have to log out.
#
# The menu files live in /usr/share (the Nautilus extension and the KDE
# service menus), but both file managers read them once, when they start.
# This script finds the instances that are actually running, steps into
# the desktop session of their owner (its D-Bus address, display and
# runtime directory) and asks them to restart.  When no file manager is
# running nothing happens: the next start reads the new files anyway.
#
# The deb package embeds this script in its postinst and postrm.  It also
# runs by hand:
#
#   sh packaging/shell/refresh-file-managers.sh
#   sudo sh /usr/lib/zipbox/refresh-file-managers.sh
#
# Everything here is best effort: a session that cannot be reached is
# skipped and never turns into an error.

set -u

# The values below are read out of another process, which makes them
# untrusted input for the shell command line; keep only the characters
# that occur in addresses and paths.
safe_value() {
    [ -n "$1" ] || return 1
    case "$1" in
    *[!A-Za-z0-9_./:=@,+~-]*) return 1 ;;
    esac
    return 0
}

# proc_env PID NAME - one variable out of /proc/PID/environ.
proc_env() {
    [ -r "/proc/$1/environ" ] || return 0
    tr '\0' '\n' <"/proc/$1/environ" 2>/dev/null |
        sed -n "s/^$2=//p" | head -n 1
}

# as_session PID COMMAND... - runs COMMAND inside the desktop session
# that owns PID: directly for the same user, through su for root.
as_session() {
    pid=$1
    shift
    uid=$(stat -c %u "/proc/$pid" 2>/dev/null) || return 0
    [ -n "$uid" ] || return 0

    assignments=
    for name in DBUS_SESSION_BUS_ADDRESS XDG_RUNTIME_DIR DISPLAY WAYLAND_DISPLAY; do
        value=$(proc_env "$pid" "$name")
        safe_value "$value" || continue
        assignments="$assignments $name=$value"
    done

    if [ "$uid" = "$(id -u)" ]; then
        # Same user: nothing to hand over.
        env $assignments "$@" >/dev/null 2>&1 || true
        return 0
    fi

    user=$(id -nu "$uid" 2>/dev/null) || return 0
    [ -n "$user" ] || return 0
    words=$*
    # shellcheck disable=SC2086
    su -s /bin/sh "$user" -c "env$assignments $words" >/dev/null 2>&1 || true
}

# session_uids PROCESS... - the distinct users that run one of them.
session_uids() {
    for wanted in "$@"; do
        for found in $(pgrep -x "$wanted" 2>/dev/null); do
            stat -c %u "/proc/$found" 2>/dev/null
        done
    done | sort -u
}

# owner_pid UID PROCESS... - first PID of one of them that UID owns.
owner_pid() {
    wanted_uid=$1
    shift
    for wanted in "$@"; do
        for found in $(pgrep -x "$wanted" 2>/dev/null); do
            if [ "$(stat -c %u "/proc/$found" 2>/dev/null)" = "$wanted_uid" ]; then
                echo "$found"
                return 0
            fi
        done
    done
    return 0
}

# --- GNOME Files (Nautilus) --------------------------------------------
# --quit asks the running instance to exit over D-Bus; it comes back the
# next time a window is opened, so the extension list is read again.  A
# build that ignores the option is stopped the hard way instead.
for pid in $(pgrep -x nautilus 2>/dev/null); do
    as_session "$pid" nautilus --quit
    tries=0
    while kill -0 "$pid" 2>/dev/null && [ "$tries" -lt 20 ]; do
        sleep 0.1
        tries=$((tries + 1))
    done
    if kill -0 "$pid" 2>/dev/null; then
        as_session "$pid" kill -TERM "$pid"
    fi
done

# --- KDE (Dolphin, Plasma) --------------------------------------------
# The service menus go through a cache; rebuilding it inside the user's
# session is what makes the new submenu appear.
kbuildsycoca=
if command -v kbuildsycoca6 >/dev/null 2>&1; then
    kbuildsycoca=kbuildsycoca6
elif command -v kbuildsycoca5 >/dev/null 2>&1; then
    kbuildsycoca=kbuildsycoca5
fi

if [ -n "$kbuildsycoca" ]; then
    for session_uid in $(session_uids plasmashell kded6 kded5 dolphin); do
        pid=$(owner_pid "$session_uid" plasmashell kded6 kded5 dolphin)
        [ -n "$pid" ] || continue
        as_session "$pid" "$kbuildsycoca" --noincremental
    done
fi

exit 0
