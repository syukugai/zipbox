#!/usr/bin/env python3
"""7zipShell integration for Nautilus (GNOME Files).

One "7zipShell" submenu in the context menu, the verbs of the Windows
7-Zip shell extension (see docs/7ZIP-FM-SPEC.md §8.2).  Every item runs
the 7zipShell binary in command line mode and reports the result in a
dialog, because a command line action has no window of its own and a
silent click looks like it did nothing.

The work runs on a background thread so a long extraction never blocks
the file manager.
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


ARCHIVE_EXTENSIONS = {
    "7z", "zip", "rar", "tar", "gz", "tgz", "bz2", "xz", "cab", "iso",
    "wim", "001", "zst",
}

# The CRC SHA submenu: the method, the label, the hash file extension.
HASH_METHODS = [
    ("CRC32", "CRC-32", "crc32"),
    ("CRC64", "CRC-64", "crc64"),
    ("XXH64", "XXH64", "xxh64"),
    ("MD5", "MD5", "md5"),
    ("SHA1", "SHA-1", "sha1"),
    ("SHA256", "SHA-256", "sha256"),
    ("SHA384", "SHA-384", "sha384"),
    ("SHA512", "SHA-512", "sha512"),
    ("SHA3-256", "SHA3-256", "sha3-256"),
    ("BLAKE2sp", "BLAKE2sp", "blake2sp"),
]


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
    """Shows the result of an action.

    A dialog is used rather than a notification: a notification is easy
    to miss, and then the click looks like it did nothing at all.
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
    # No zenity: the log is the only report there is.
    print(f"{title}: {body}")


def launch(binary, args, title):
    """Runs the action on a background thread and reports the result."""

    def work():
        log(f"run: {binary} {' '.join(args)}")
        try:
            done = subprocess.run(
                [binary] + args,
                stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                timeout=3600,
            )
        except OSError as error:
            report(T("7zipShell failed", "7zipShell 出错"), str(error), error=True)
            return
        output = done.stdout.decode("utf-8", "replace")
        if done.returncode == 0:
            report(title, output)
        else:
            report(T("7zipShell failed", "7zipShell 出错"), output[-600:], error=True)

    threading.Thread(target=work, daemon=True).start()


def is_archive(path):
    name = os.path.basename(path)
    if "." not in name:
        return False
    return name.rsplit(".", 1)[1].lower() in ARCHIVE_EXTENSIONS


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
                    self._item("open", T("Open archive", "打开压缩包"),
                               lambda: self._run(binary, ["--open", paths[0]])))
            stem = os.path.splitext(os.path.basename(archives[0]))[0]
            submenu.append_item(
                self._item("extract-here", T("Extract Here", "解压到当前文件夹"),
                           lambda: self._run(binary, ["--extract-here"] + archives)))
            submenu.append_item(
                self._item("extract-to-name", T('Extract to "%s/"', '解压到“%s/”') % stem,
                           lambda: self._run(binary, ["--extract-to-name"] + archives)))
            submenu.append_item(
                self._item("extract-dialog", T("Extract files...", "解压文件..."),
                           lambda: self._run(binary, ["--extract-dialog"] + archives)))
            submenu.append_item(
                self._item("test", T("Test archive", "测试压缩包"),
                           lambda: self._run(binary, ["--test"] + archives)))

        # ---- compress -------------------------------------------------
        name = os.path.splitext(os.path.basename(paths[0]))[0]
        submenu.append_item(
            self._item("add", T("Add to archive...", "添加到压缩包..."),
                       lambda: self._run(binary, ["--add-dialog"] + paths)))
        submenu.append_item(
            self._item("add-7z", T('Add to "%s.7z"', '添加到“%s.7z”') % name,
                       lambda: self._run(binary, ["--add-quick", "7z"] + paths)))
        submenu.append_item(
            self._item("add-zip", T('Add to "%s.zip"', '添加到“%s.zip”') % name,
                       lambda: self._run(binary, ["--add-quick", "zip"] + paths)))

        # ---- CRC SHA --------------------------------------------------
        if single and os.path.isfile(paths[0]):
            crc = Nautilus.Menu()
            for method, label, _ext in HASH_METHODS:
                crc.append_item(
                    self._item(f"crc-{method}", label,
                               lambda m=method: self._run(binary, ["--crc", m, paths[0]])))
            crc.append_item(
                self._item("crc-all", "*",
                           lambda: self._run(binary, ["--crc", "*", paths[0]])))
            crc.append_item(
                self._item("crc-save", T("SHA-256 -> file.sha256", "SHA-256 -> 文件.sha256"),
                           lambda: self._run(binary, ["--crc-save", "SHA256", paths[0]])))
            crc.append_item(
                self._item("crc-check", T("Checksum : Test", "校验值：测试"),
                           lambda: self._run(binary, ["--crc-check", paths[0]])))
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
            import traceback
            try:
                callback()
            except Exception:
                traceback.print_exc()

        item.connect("activate", on_activate)
        return item

    def _run(self, binary, args):
        launch(binary, args, "7zipShell")


def unquote(uri):
    from urllib.parse import unquote as _unquote

    return _unquote(uri[len("file://"):])
