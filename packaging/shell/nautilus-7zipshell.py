#!/usr/bin/env python3
"""7zipShell integration for Nautilus (GNOME Files).

One "7zipShell" submenu in the context menu, the verbs of the Windows
7-Zip shell extension (see docs/7ZIP-FM-SPEC.md §8.2).  Each item starts
the 7zipShell binary with --menu, which then does the whole job itself:
it asks for the password of an encrypted archive in its own window and
reports the result in its own window.

The extension only starts the process and returns.  Everything else
would run inside the file manager, where starting processes from a
worker thread can block on its locks (this was measured: a click once
waited three minutes before anything appeared).  GLib.spawn_async is
the one way to start a process from a GLib application that cannot do
that, and no threads are used at all.
"""

import os
import shutil
import time

import gi

gi.require_version("Nautilus", "4.0")
from gi.repository import GLib, GObject, Nautilus  # noqa: E402

BINARY = "/usr/bin/7zipShell"
LOG = os.path.expanduser("~/.cache/7zipShell/menu.log")

LANG = os.environ.get("LANGUAGE", os.environ.get("LANG", "")).lower()
ZH = LANG.startswith("zh")


def T(english, chinese):
    return chinese if ZH else english


ARCHIVE_EXTENSIONS = {
    "7z", "zip", "rar", "tar", "gz", "tgz", "bz2", "xz", "cab", "iso",
    "wim", "001", "zst",
}

# The CRC SHA submenu: the method and its label.
HASH_METHODS = [
    ("CRC32", "CRC-32"),
    ("CRC64", "CRC-64"),
    ("XXH64", "XXH64"),
    ("MD5", "MD5"),
    ("SHA1", "SHA-1"),
    ("SHA256", "SHA-256"),
    ("SHA384", "SHA-384"),
    ("SHA512", "SHA-512"),
    ("SHA3-256", "SHA3-256"),
    ("BLAKE2sp", "BLAKE2sp"),
]


def find_binary():
    """The packaged binary, or a development build when running from source."""
    for candidate in (BINARY, shutil.which("7zipShell")):
        if candidate and os.path.isfile(candidate) and os.access(candidate, os.X_OK):
            return candidate
    return None


def log(message):
    """Keeps a log of what the menu did, with the time of each click."""
    stamp = time.strftime("%H:%M:%S") + f".{int(time.time() * 100) % 100:02d}"
    try:
        os.makedirs(os.path.dirname(LOG), exist_ok=True)
        with open(LOG, "a") as handle:
            handle.write(f"[{stamp}] {message}\n")
    except OSError:
        pass


def launch(binary, args):
    """Starts one action and returns at once.

    The binary runs with --menu: it prompts and reports in windows of
    its own, so nothing more is needed here.
    """
    log(f"run: {' '.join(args)}")
    try:
        GLib.spawn_async(
            argv=[binary, "--menu"] + args,
            flags=GLib.SpawnFlags.STDOUT_TO_DEV_NULL
            | GLib.SpawnFlags.STDERR_TO_DEV_NULL,
        )
    except GLib.Error as error:
        log(f"spawn failed: {error}")


def is_archive(path):
    name = os.path.basename(path)
    if "." not in name:
        return False
    return name.rsplit(".", 1)[1].lower() in ARCHIVE_EXTENSIONS


def unquote(uri):
    from urllib.parse import unquote as _unquote

    return _unquote(uri[len("file://"):])


class SevenZipShellExtension(GObject.GObject, Nautilus.MenuProvider):
    # The GType name is derived from the module name otherwise, and
    # "7zipshell.py" starts with a digit, which GType refuses.
    __gtype_name__ = "ZsNautilusMenuExtension"

    def get_file_items(self, *args):
        # Nautilus 4 calls get_file_items(files); older versions call
        # get_file_items(window, files).
        files = args[-1]
        paths = [unquote(f.get_uri()) for f in files if f.get_uri_scheme() == "file"]
        paths = [p for p in paths if os.path.exists(p)]
        if not paths:
            return []

        binary = find_binary()
        if binary is None:
            return []

        archives = [p for p in paths if is_archive(p)]
        single = len(paths) == 1
        submenu = Nautilus.Menu()

        # ---- archives -------------------------------------------------
        if archives:
            if single:
                submenu.append_item(
                    self._item(
                        "open",
                        T("Open archive", "打开压缩包"),
                        lambda: launch(binary, ["--open", paths[0]]),
                    )
                )
            stem = os.path.splitext(os.path.basename(archives[0]))[0]
            submenu.append_item(
                self._item(
                    "extract-here",
                    T("Extract Here", "解压到当前文件夹"),
                    lambda: launch(binary, ["--extract-here"] + archives),
                )
            )
            submenu.append_item(
                self._item(
                    "extract-to-name",
                    T('Extract to "%s/"', '解压到“%s/”') % stem,
                    lambda: launch(binary, ["--extract-to-name"] + archives),
                )
            )
            submenu.append_item(
                self._item(
                    "extract-dialog",
                    T("Extract files...", "解压文件..."),
                    lambda: launch(binary, ["--extract-dialog"] + archives),
                )
            )
            submenu.append_item(
                self._item(
                    "test",
                    T("Test archive", "测试压缩包"),
                    lambda: launch(binary, ["--test"] + archives),
                )
            )

        # ---- compress -------------------------------------------------
        name = os.path.splitext(os.path.basename(paths[0]))[0]
        submenu.append_item(
            self._item(
                "add",
                T("Add to archive...", "添加到压缩包..."),
                lambda: launch(binary, ["--add-dialog"] + paths),
            )
        )
        submenu.append_item(
            self._item(
                "add-7z",
                T('Add to "%s.7z"', '添加到“%s.7z”') % name,
                lambda: launch(binary, ["--add-quick", "7z"] + paths),
            )
        )
        submenu.append_item(
            self._item(
                "add-zip",
                T('Add to "%s.zip"', '添加到“%s.zip”') % name,
                lambda: launch(binary, ["--add-quick", "zip"] + paths),
            )
        )

        # ---- CRC SHA --------------------------------------------------
        if single and os.path.isfile(paths[0]):
            crc = Nautilus.Menu()
            for method, label in HASH_METHODS:
                crc.append_item(
                    self._item(
                        f"crc-{method}",
                        label,
                        lambda m=method: launch(binary, ["--crc", m, paths[0]]),
                    )
                )
            crc.append_item(
                self._item(
                    "crc-all",
                    "*",
                    lambda: launch(binary, ["--crc", "*", paths[0]]),
                )
            )
            crc.append_item(
                self._item(
                    "crc-save",
                    T("SHA-256 -> file.sha256", "SHA-256 -> 文件.sha256"),
                    lambda: launch(binary, ["--crc-save", "SHA256", paths[0]]),
                )
            )
            crc.append_item(
                self._item(
                    "crc-check",
                    T("Checksum : Test", "校验值：测试"),
                    lambda: launch(binary, ["--crc-check", paths[0]]),
                )
            )
            item = Nautilus.MenuItem(
                name="7zipshell.crc",
                label=T("CRC SHA", "CRC SHA"),
                tip=T("Checksums", "校验值"),
            )
            item.set_submenu(crc)
            submenu.append_item(item)

        item = Nautilus.MenuItem(
            name="7zipshell::top",
            label="7zipShell",
            tip=T("Compress or extract with 7zipShell", "用 7zipShell 压缩或解压"),
            icon="package-x-generic",
        )
        item.set_submenu(submenu)
        return [item]

    def get_background_items(self, *args):
        # Nothing on the folder background: the verbs act on the
        # selection, and a folder background has none.
        return []

    def _item(self, name, label, callback):
        item = Nautilus.MenuItem(name=f"7zipshell::{name}", label=label, tip=label)

        def on_activate(_item):
            try:
                callback()
            except Exception as error:
                log(f"activate {name} raised: {error!r}")

        item.connect("activate", on_activate)
        return item
