#!/usr/bin/env bash
# Install the 7zipShell file-manager context menu for the current user.
#
#   Nautilus (GNOME Files):
#     - with python3-nautilus: a top-level "7zipShell" menu
#     - without it:           Scripts -> 7zipShell -> ...
#   Dolphin (KDE):            a "7zipShell" service submenu
#
# Usage:
#   ./packaging/install-file-manager-integration.sh [--binary PATH]
#                                                   [--libdir DIR]
#                                                   [--scripts]
#                                                   [--force]
#                                                   [--uninstall]
#
# If the .deb package is installed it registers the menus system-wide; this
# script then only reports that and changes nothing.  Use --force to install a
# per-user menu anyway (for example to try a local development build).
#
# No administrator privileges are required.

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"
DATA_HOME="${XDG_DATA_HOME:-$HOME/.local/share}"

NAUTILUS_PY_DIR="$DATA_HOME/nautilus-python/extensions"
# Nautilus < 43 used a different user directory; keep it clean on uninstall.
NAUTILUS_PY_DIR_LEGACY="$DATA_HOME/nautilus/python-extensions"
NAUTILUS_SCRIPT_DIR="$DATA_HOME/nautilus/scripts/7zipShell"
DOLPHIN_DIR="$DATA_HOME/kio/servicemenus"

BINARY=""
LIBDIR=""
FORCE_SCRIPTS=0
FORCE_USER=0
UNINSTALL=0

usage() {
    sed -n '2,21p' "$0" | sed 's/^# \{0,1\}//'
}

while [ $# -gt 0 ]; do
    case "$1" in
        --binary) BINARY="${2:-}"; shift 2 ;;
        --libdir) LIBDIR="${2:-}"; shift 2 ;;
        --scripts) FORCE_SCRIPTS=1; shift ;;
        --force) FORCE_USER=1; shift ;;
        --uninstall) UNINSTALL=1; shift ;;
        -h|--help) usage; exit 0 ;;
        *) echo "Unknown option: $1" >&2; usage; exit 1 ;;
    esac
done

uninstall() {
    rm -f "$NAUTILUS_PY_DIR/nautilus_7zipshell.py"
    rm -f "$NAUTILUS_PY_DIR_LEGACY/nautilus_7zipshell.py"
    rm -rf "$NAUTILUS_SCRIPT_DIR"
    rm -f "$DOLPHIN_DIR/7zipShell.desktop"
    echo "已卸载 7zipShell 文件管理器集成。"
    echo "重启 Nautilus（nautilus -q）后生效。"
    exit 0
}

if [ "$UNINSTALL" = 1 ]; then
    uninstall
fi

# -- resolve the binary ------------------------------------------------------
if [ -z "$BINARY" ]; then
    BINARY="${SEVENZIP_GUI_BIN:-}"
fi
if [ -z "$BINARY" ] && command -v 7zipShell >/dev/null 2>&1; then
    BINARY="$(command -v 7zipShell)"
fi
if [ -z "$BINARY" ] && [ -x "$HOME/.local/bin/7zipShell" ]; then
    BINARY="$HOME/.local/bin/7zipShell"
fi
if [ -z "$BINARY" ]; then
    for candidate in "$PROJECT_DIR/build/7zipShell" "$PROJECT_DIR/build/7z-Gui" \
                     "$PROJECT_DIR/../../bin/7zipShell" \
                     "/usr/bin/7zipShell" "/usr/local/bin/7zipShell"; do
        if [ -x "$candidate" ]; then
            BINARY="$candidate"
            break
        fi
    done
fi
if [ -z "$BINARY" ] || [ ! -x "$BINARY" ]; then
    echo "错误：找不到 7zipShell 可执行文件。" >&2
    echo "请先构建（cmake --build build）或用 --binary PATH 指定路径。" >&2
    exit 1
fi
BINARY="$(cd "$(dirname "$BINARY")" && pwd)/$(basename "$BINARY")"

# -- optional private library directory -------------------------------------
# A local development build may need extra shared libraries (for example a
# libxcb-cursor that is not installed system-wide).  Shipped builds do not.
if [ -z "$LIBDIR" ]; then
    for candidate in "$HOME/local-libs" "$(dirname "$BINARY")/local-libs" \
                     "$PROJECT_DIR/local-libs"; do
        if [ -d "$candidate" ]; then
            LIBDIR="$candidate"
            break
        fi
    done
fi

# -- detect nautilus python support -----------------------------------------
PY_LOADER=""
for candidate in \
    /usr/lib/x86_64-linux-gnu/nautilus/extensions-4/libnautilus-python.so \
    /usr/lib/nautilus/extensions-4/libnautilus-python.so \
    /usr/lib64/nautilus/extensions-4/libnautilus-python.so; do
    if [ -f "$candidate" ]; then
        PY_LOADER="$candidate"
        break
    fi
done
PY_TYPELIB=""
for candidate in \
    /usr/lib/x86_64-linux-gnu/girepository-1.0/Nautilus-4.0.typelib \
    /usr/lib/girepository-1.0/Nautilus-4.0.typelib \
    /usr/lib64/girepository-1.0/Nautilus-4.0.typelib; do
    if [ -f "$candidate" ]; then
        PY_TYPELIB="$candidate"
        break
    fi
done

PY_SUPPORT=0
if [ -n "$PY_LOADER" ] && [ -n "$PY_TYPELIB" ]; then
    PY_SUPPORT=1
fi

# -- system-wide integration (installed by the .deb) ------------------------
SYSTEM_NAUTILUS=""
SYSTEM_DOLPHIN=""
for candidate in \
    /usr/share/nautilus-python/extensions/nautilus_7zipshell.py \
    /usr/local/share/nautilus-python/extensions/nautilus_7zipshell.py; do
    if [ -f "$candidate" ]; then
        SYSTEM_NAUTILUS="$candidate"
        break
    fi
done
for candidate in \
    /usr/share/kio/servicemenus/7zipShell.desktop \
    /usr/local/share/kio/servicemenus/7zipShell.desktop; do
    if [ -f "$candidate" ]; then
        SYSTEM_DOLPHIN="$candidate"
        break
    fi
done

NAUTILUS_MODE=""
DOLPHIN_MODE=""
if [ -n "$SYSTEM_NAUTILUS" ] && [ "$FORCE_USER" = 0 ] && [ "$FORCE_SCRIPTS" = 0 ]; then
    # The package already ships a top-level menu; a second copy would
    # duplicate every entry, so drop our per-user files instead.
    rm -f "$NAUTILUS_PY_DIR/nautilus_7zipshell.py"
    rm -f "$NAUTILUS_PY_DIR_LEGACY/nautilus_7zipshell.py"
    rm -rf "$NAUTILUS_SCRIPT_DIR"
    NAUTILUS_MODE="system"
fi

# -- install the Nautilus python extension ----------------------------------
if [ -z "$NAUTILUS_MODE" ]; then
    mkdir -p "$NAUTILUS_PY_DIR"
    sed -e "s|@BINARY@|$BINARY|g" -e "s|@LIBDIR@|$LIBDIR|g" \
        "$PROJECT_DIR/packaging/integration/nautilus/nautilus_7zipshell.py" \
        > "$NAUTILUS_PY_DIR/nautilus_7zipshell.py"
    chmod 644 "$NAUTILUS_PY_DIR/nautilus_7zipshell.py"
    rm -f "$NAUTILUS_PY_DIR/7zipShell.py" "$NAUTILUS_PY_DIR_LEGACY/7zipShell.py"
fi

# -- fallback: Nautilus Scripts ---------------------------------------------
make_script() {
    local name="$1"
    local args="$2"
    local target="$NAUTILUS_SCRIPT_DIR/$name"
    mkdir -p "$(dirname "$target")"
    BINARY="$BINARY" LIBDIR="$LIBDIR" SCRIPT_ARGS="$args" \
    python3 - "$PROJECT_DIR/packaging/integration/nautilus/script.py.in" \
              "$target" <<'PY'
import json
import os
import pathlib
import sys

template = pathlib.Path(sys.argv[1]).read_text()
args = json.loads(os.environ["SCRIPT_ARGS"])
content = (template
           .replace("@BINARY@", os.environ["BINARY"])
           .replace("@LIBDIR@", os.environ["LIBDIR"])
           .replace("@ARGS@", json.dumps(args)))
pathlib.Path(sys.argv[2]).write_text(content)
PY
    chmod 755 "$target"
}

install_scripts() {
    rm -rf "$NAUTILUS_SCRIPT_DIR"
    make_script "Extract Here" '["--extract-here"]'
    make_script "Extract to..." '["--extract-dialog"]'
    make_script "Add to Archive..." '["--add-dialog"]'
    make_script "Compress Here" '["--add-quick"]'
    make_script "Test Archive" '["--test"]'
    make_script "CRC SHA/CRC32" '["--crc", "CRC32"]'
    make_script "CRC SHA/SHA-1" '["--crc", "SHA1"]'
    make_script "CRC SHA/SHA-256" '["--crc", "SHA256"]'
}

if [ -z "$NAUTILUS_MODE" ]; then
    if [ "$PY_SUPPORT" = 1 ] && [ "$FORCE_SCRIPTS" = 0 ]; then
        # The python extension gives a real top-level menu; drop old fallbacks.
        rm -rf "$NAUTILUS_SCRIPT_DIR"
        NAUTILUS_MODE="python"
    else
        install_scripts
        NAUTILUS_MODE="scripts"
    fi
fi

# -- Dolphin (KDE) service menu ---------------------------------------------
if [ -n "$SYSTEM_DOLPHIN" ] && [ "$FORCE_USER" = 0 ]; then
    rm -f "$DOLPHIN_DIR/7zipShell.desktop"
    DOLPHIN_MODE="system"
else
    mkdir -p "$DOLPHIN_DIR"
    if [ -n "$LIBDIR" ]; then
        sed -e "s|^Exec=|Exec=env LD_LIBRARY_PATH=$LIBDIR |" \
            -e "s|@BINARY@|$BINARY|g" \
            "$PROJECT_DIR/packaging/integration/dolphin/7zipShell.desktop" \
            > "$DOLPHIN_DIR/7zipShell.desktop"
    else
        sed "s|@BINARY@|$BINARY|g" \
            "$PROJECT_DIR/packaging/integration/dolphin/7zipShell.desktop" \
            > "$DOLPHIN_DIR/7zipShell.desktop"
    fi
    chmod 644 "$DOLPHIN_DIR/7zipShell.desktop"
    DOLPHIN_MODE="user"
fi

# -- report ------------------------------------------------------------------
echo "7zipShell 文件管理器集成已安装"
echo "  可执行文件: $BINARY"
case "$NAUTILUS_MODE" in
    system) echo "  Nautilus  : 系统扩展（已由安装包提供）: $SYSTEM_NAUTILUS" ;;
    python) echo "  Nautilus  : python 扩展" ;;
    scripts) echo "  Nautilus  : Scripts 脚本" ;;
esac
if [ -n "$LIBDIR" ]; then
    echo "  私有库目录: $LIBDIR"
fi

if [ "$NAUTILUS_MODE" = "system" ]; then
    echo "  菜单位置  : 右键 → 7zipShell（使用系统安装的 /usr/bin/7zipShell）"
    echo
    echo "提示：如需让右键菜单使用当前构建的可执行文件，加 --force 重新运行。"
elif [ "$NAUTILUS_MODE" = "python" ]; then
    echo "  菜单位置  : 右键 → 7zipShell"
elif [ "$NAUTILUS_MODE" = "scripts" ]; then
    echo "  菜单位置  : 右键 → 脚本/Scripts → 7zipShell"
    echo
    echo "提示：安装 python3-nautilus 后可获得同级“7zipShell”菜单："
    echo "  sudo apt install python3-nautilus"
    echo "  然后重新运行本脚本并重启 Nautilus（nautilus -q）。"
fi

case "$DOLPHIN_MODE" in
    system) echo "  Dolphin   : 系统 service menu（已由安装包提供）" ;;
    user) echo "  Dolphin   : 右键 → 7zipShell" ;;
esac

echo
echo "Nautilus 正在运行，python 扩展开启新窗口后生效（或执行 nautilus -q）。"
echo "Scripts 方式会立即生效，无需重启。"
