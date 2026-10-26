#!/usr/bin/env python3
"""7zipShell integration for Nautilus (GNOME Files).

Adds a top-level "7zipShell" menu to the file context menu with compression,
extraction, test and checksum actions.  The heavy lifting is done by the
7zipShell binary so the extension stays a thin launcher.

Installed to ~/.local/share/nautilus-python/extensions/ by
packaging/install-file-manager-integration.sh.
"""

import os
import shutil
import subprocess

import gi

gi.require_version("Nautilus", "4.0")
from gi.repository import GObject, Nautilus  # noqa: E402

# Replaced with the resolved binary path by the installer.
BINARY = "@BINARY@"
# Optional private library directory (a development build may need it).
LIBDIR = "@LIBDIR@"

LANG = os.environ.get("LANGUAGE", os.environ.get("LANG", "")).lower()
ZH = LANG.startswith("zh")


def T(english, chinese):
    return chinese if ZH else english


def find_binary():
    env = os.environ.get("SEVENZIP_GUI_BIN")
    candidates = [env, BINARY]
    which = shutil.which("7zipShell")
    if which:
        candidates.append(which)
    candidates.extend([
        "/usr/bin/7zipShell",
        "/usr/local/bin/7zipShell",
        os.path.expanduser("~/.local/bin/7zipShell"),
    ])
    for candidate in candidates:
        if candidate and os.path.isfile(candidate) and os.access(candidate, os.X_OK):
            return candidate
    return None


def child_environment():
    env = os.environ.copy()
    if LIBDIR and os.path.isdir(LIBDIR):
        old = env.get("LD_LIBRARY_PATH", "")
        env["LD_LIBRARY_PATH"] = LIBDIR + (":" + old if old else "")
    return env


def launch(binary, args):
    try:
        subprocess.Popen(
            [binary, *args],
            start_new_session=True,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            env=child_environment(),
        )
    except OSError:
        pass


ARCHIVE_SUFFIXES = {
    "7z", "zip", "rar", "tar", "gz", "tgz", "bz2", "xz", "lzma",
    "cab", "iso", "wim", "001", "z", "lz", "zst", "arj", "lzh",
}


def is_archive(path):
    name = os.path.basename(path).lower()
    if name.endswith(".7z.001") or ".part1.rar" in name:
        return True
    return name.rsplit(".", 1)[-1] in ARCHIVE_SUFFIXES


class SevenZipShellProvider(GObject.GObject, Nautilus.MenuProvider):
    # GType names must start with a letter; the module name is not part of
    # it, but PyGObject derives it when this is missing.
    __gtype_name__ = "SevenZipShellProvider"

    def _paths(self, files):
        paths = []
        for file_info in files:
            location = file_info.get_location()
            if not location or location.get_uri_scheme() != "file":
                continue
            path = location.get_path()
            if path:
                paths.append(path)
        return paths

    def _menu_item(self, name, label, icon, callback):
        item = Nautilus.MenuItem(
            name="7zipShell::%s" % name, label=label, tip=label, icon=icon
        )
        item.connect("activate", callback)
        return item

    def get_file_items(self, *args):
        files = args[-1]
        paths = self._paths(files)
        if not paths:
            return []
        binary = find_binary()
        if not binary:
            return []

        archives = [path for path in paths if is_archive(path)]
        submenu = Nautilus.Menu()

        if archives:
            submenu.append_item(self._menu_item(
                "ExtractHere", T("Extract Here", "解压到当前文件夹"),
                "archive-extract",
                lambda _item: launch(binary, ["--extract-here", *archives])))
            submenu.append_item(self._menu_item(
                "ExtractTo", T("Extract to...", "解压到..."),
                "folder-open",
                lambda _item: launch(binary, ["--extract-dialog", *archives])))
            submenu.append_item(self._menu_item(
                "TestArchive", T("Test Archive", "测试压缩包"),
                "dialog-information",
                lambda _item: launch(binary, ["--test", *archives])))

        submenu.append_item(self._menu_item(
            "AddToArchive", T("Add to Archive...", "添加到压缩包..."),
            "package-x-generic",
            lambda _item: launch(binary, ["--add-dialog", *paths])))
        submenu.append_item(self._menu_item(
            "AddQuick", T("Compress Here", "压缩到当前文件夹"),
            "document-save",
            lambda _item: launch(binary, ["--add-quick", *paths])))

        crc_menu = Nautilus.Menu()
        for method, label in (("CRC32", "CRC32"), ("SHA1", "SHA-1"),
                              ("SHA256", "SHA-256")):
            crc_menu.append_item(self._menu_item(
                "CRC" + method, label, "edit-copy",
                lambda _item, m=method: launch(binary, ["--crc", m, *paths])))
        crc_item = Nautilus.MenuItem(
            name="7zipShell::CRC", label=T("CRC SHA", "CRC 校验值"),
            tip=T("Compute checksums", "计算校验值"), icon="edit-copy")
        crc_item.set_submenu(crc_menu)
        submenu.append_item(crc_item)

        submenu.append_item(self._menu_item(
            "Open", T("Open in 7zipShell", "在 7zipShell 中打开"),
            "system-file-manager",
            lambda _item: launch(binary, ["--open", paths[0]])))

        top = Nautilus.MenuItem(
            name="7zipShell::Menu", label="7zipShell",
            tip=T("Compress or extract with 7zipShell",
                  "使用 7zipShell 压缩或解压"),
            icon="package-x-generic")
        top.set_submenu(submenu)
        return [top]

    def get_background_items(self, *args):
        current_folder = args[-1]
        location = current_folder.get_location()
        if not location or location.get_uri_scheme() != "file":
            return []
        path = location.get_path()
        if not path:
            return []
        binary = find_binary()
        if not binary:
            return []

        submenu = Nautilus.Menu()
        submenu.append_item(self._menu_item(
            "BackgroundAdd", T("Add This Folder to Archive...",
                               "将此文件夹添加到压缩包..."),
            "package-x-generic",
            lambda _item: launch(binary, ["--add-dialog", path])))
        submenu.append_item(self._menu_item(
            "BackgroundQuick", T("Compress This Folder Here",
                                 "在此处压缩此文件夹"),
            "document-save",
            lambda _item: launch(binary, ["--add-quick", path])))

        top = Nautilus.MenuItem(
            name="7zipShell::BackgroundMenu", label="7zipShell",
            tip=T("Compress this folder", "压缩此文件夹"),
            icon="package-x-generic")
        top.set_submenu(submenu)
        return [top]
