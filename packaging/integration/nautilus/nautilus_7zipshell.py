#!/usr/bin/env python3
"""7zipShell integration for Nautilus (GNOME Files).

Adds a single "7zipShell" submenu to the file context menu.  Each item runs
the 7zipShell binary in command line mode and then reports the result in a
dialog, because a command line action has no window of its own: without the
dialog a click would look like it did nothing.

The work runs on a background thread, so a long extraction never blocks the
file manager.
"""

import os
import shutil
import subprocess
import threading

import gi

gi.require_version("Nautilus", "4.0")
from gi.repository import GObject, Nautilus  # noqa: E402

BINARY = "/usr/bin/7zipShell"
LOG = os.path.expanduser("~/.cache/7zipShell/menu.log")

LANG = os.environ.get("LANGUAGE", os.environ.get("LANG", "")).lower()
ZH = LANG.startswith("zh")


def T(english, chinese):
    return chinese if ZH else english


def find_binary():
    """The packaged binary, or a development build when running from source."""
    for candidate in (BINARY, shutil.which("7zipShell")):
        if candidate and os.path.isfile(candidate) and os.access(candidate, os.X_OK):
            return candidate
    return None


def log(message):
    """Keep a log of what the menu did, for when a dialog is missed."""
    try:
        os.makedirs(os.path.dirname(LOG), exist_ok=True)
        with open(LOG, "a") as handle:
            handle.write(message + "\n")
    except OSError:
        pass


def report(title, body, error=False):
    """Show the result of an action.

    A dialog is used rather than a notification: a notification is easy to
    miss (and can be switched off), and then the click looks like it did
    nothing at all.
    """
    body = body.strip() or T("Done", "完成")
    log(f"{title}: {body}")

    zenity = shutil.which("zenity")
    if zenity:
        try:
            subprocess.run(
                [
                    zenity,
                    "--error" if error else "--info",
                    f"--title={title}",
                    f"--text={body}",
                    "--no-wrap",
                ],
                stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
            return
        except OSError:
            pass

    try:
        subprocess.run(
            ["notify-send", "--app-name=7zipShell", "--icon=archive", title, body],
            timeout=5,
            check=False,
        )
    except (OSError, subprocess.SubprocessError):
        pass


def launch(binary, args):
    """Run 7zipShell without blocking the file manager, then report."""

    def work():
        try:
            result = subprocess.run(
                [binary, *args],
                capture_output=True,
                text=True,
                stdin=subprocess.DEVNULL,
            )
        except Exception as error:  # noqa: BLE001 - show the user anything
            report(T("7zipShell failed", "7zipShell 出错"), str(error), error=True)
            return

        output = "\n".join(
            part.strip()
            for part in (result.stdout, result.stderr)
            if part and part.strip()
        )
        if result.returncode == 0:
            report("7zipShell", output[-600:])
        else:
            report(T("7zipShell failed", "7zipShell 出错"), output[-600:], error=True)

    threading.Thread(target=work, daemon=True).start()


ARCHIVE_SUFFIXES = {
    "7z", "zip", "rar", "tar", "gz", "tgz", "bz2", "xz", "lzma",
    "cab", "iso", "wim", "zst", "lz4", "arj", "lzh",
}


def is_archive(path):
    name = os.path.basename(path).lower()
    return "." in name and name.rsplit(".", 1)[1] in ARCHIVE_SUFFIXES


class SevenZipShellExtension(GObject.GObject, Nautilus.MenuProvider):
    """One menu: extract, compress, test."""

    def __init__(self):
        super().__init__()
        log(f"provider created id={id(self)}")

    def get_file_items(self, *args):
        if args[-1]:
            log(f"menu requested for {len(args[-1])} file(s)")
        # Nautilus 4 calls get_file_items(files), older versions
        # get_file_items(window, files).
        files = args[-1]
        paths = [f.get_location().get_path() for f in files]
        paths = [p for p in paths if p]
        if not paths:
            return []

        binary = find_binary()
        if not binary:
            return []

        archives = [p for p in paths if is_archive(p)]

        submenu = Nautilus.Menu()

        if archives:
            submenu.append_item(self._item(
                "extract-here",
                T("Extract Here", "解压到当前文件夹"),
                lambda _i: launch(binary, ["--extract-here", *archives])))
            submenu.append_item(self._item(
                "extract-to",
                T("Extract to...", "解压到..."),
                lambda _i: launch(binary, ["--extract-dialog", *archives])))

        submenu.append_item(self._item(
            "compress",
            T("Compress...", "压缩..."),
            lambda _i: launch(binary, ["--add-dialog", *paths])))

        if archives:
            submenu.append_item(self._item(
                "test",
                T("Test Archive", "测试压缩包"),
                lambda _i: launch(binary, ["--test", *archives])))

        top = Nautilus.MenuItem(
            name="SevenZipShell::top",
            label="7zipShell",
            tip=T("Compress or extract with 7zipShell", "用 7zipShell 压缩或解压"),
        )
        top.set_submenu(submenu)
        return [top]

    def _item(self, name, label, callback):
        item = Nautilus.MenuItem(
            name=f"SevenZipShell::{name}",
            label=label,
        )
        item.connect("activate", callback)
        return item
