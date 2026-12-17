#!/usr/bin/env python3
"""zipbox integration for Nautilus (GNOME Files).

One "zipbox" submenu in the context menu, the verbs of the Windows
7-Zip shell extension (see docs/7ZIP-FM-SPEC.md §8.2).  Each item starts
the zipbox binary with --menu, which then does the whole job itself:
it asks for the password of an encrypted archive in its own window and
reports the result in its own window.

The extension only starts the process and returns.  Everything else
would run inside the file manager, where starting processes from a
worker thread can block on its locks (this was measured: a click once
waited three minutes before anything appeared).  GLib.spawn_async is
the one way to start a process from a GLib application that cannot do
that, and no threads are used at all.

Nautilus can select only one item through its command line and its
org.freedesktop.FileManager1 interface, so for the verbs that create
files the extension watches the child and selects everything new in
the file list directly through its selection model.
"""

import os
import shutil
import time

import gi

gi.require_version("Nautilus", "4.0")
gi.require_version("Gtk", "4.0")
from gi.repository import GLib, GObject, Gtk, Nautilus  # noqa: E402

# Replaced when the menu is installed; a leftover placeholder means the
# binary is looked up on PATH instead.
BINARY = "@BINARY@"
LOG = os.path.expanduser("~/.cache/zipbox/menu.log")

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
    candidates = []
    if os.path.isabs(BINARY) and "@" not in BINARY:
        candidates.append(BINARY)
    candidates.append(shutil.which("zipbox"))
    for candidate in candidates:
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


def spawn(binary, args, watch=None):
    """Starts one action; `watch` runs when it has finished.

    The binary runs with --menu: it prompts and reports in windows of
    its own, so nothing more is needed here.  A watch needs the child
    to be reaped by hand, which is what DO_NOT_REAP_CHILD is for.
    """
    log(f"run: {' '.join(args)}")
    flags = GLib.SpawnFlags.STDOUT_TO_DEV_NULL | GLib.SpawnFlags.STDERR_TO_DEV_NULL
    if watch is not None:
        flags |= GLib.SpawnFlags.DO_NOT_REAP_CHILD
    try:
        pid, _stdin, _stdout, _stderr = GLib.spawn_async(
            argv=[binary, "--menu"] + args, flags=flags
        )
    except GLib.Error as error:
        log(f"spawn failed: {error}")
        return None
    if watch is not None:
        def finished(child, _status):
            GLib.spawn_close_pid(child)
            try:
                watch()
            except Exception as error:  # never take the file manager down
                log(f"watch failed: {error!r}")
            return GLib.SOURCE_REMOVE

        GLib.child_watch_add(GLib.PRIORITY_DEFAULT, pid, finished)
    return pid


def launch(binary, args):
    spawn(binary, args)


def folder_entries(folder):
    try:
        return set(os.listdir(folder))
    except OSError:
        return None


def find_views(widget):
    """The list and grid views below a window, whatever the view mode."""
    if isinstance(widget, (Gtk.GridView, Gtk.ColumnView)):
        yield widget
    child = widget.get_first_child()
    while child:
        yield from find_views(child)
        child = child.get_next_sibling()


def item_path(model, position):
    try:
        item = model.get_item(position)
        while isinstance(item, Gtk.TreeListRow):
            item = item.get_item()
        return item.get_property("file").get_location().get_path()
    except Exception:
        return None


def select_new(window, folder, before, tries=0):
    """Selects every row in `folder` that was not in `before`."""
    if window is None:
        return 0
    prefix = folder.rstrip("/") + "/"
    for view in find_views(window):
        model = view.get_model()
        if not isinstance(model, Gtk.SelectionModel):
            continue
        chosen = []
        for position in range(model.get_n_items()):
            path = item_path(model, position)
            if not path or not path.startswith(prefix):
                continue
            name = path[len(prefix):]
            if "/" in name or name in before:
                continue
            chosen.append(position)
        if chosen:
            try:
                model.unselect_all()
                for position in chosen:
                    model.select_item(position, False)
                view.scroll_to(chosen[0], Gtk.ListScrollFlags.NONE, None)
            except Exception as error:
                log(f"select failed: {error!r}")
            return len(chosen)
    return 0


def launch_and_select(binary, args, folder):
    """Runs an action that creates files, then selects them."""
    before = folder_entries(folder)
    if before is None:
        launch(binary, args)
        return
    app = Gtk.Application.get_default()
    # The window is held for as long as the child runs (a few seconds):
    # a weak reference to the Python wrapper is gone by then even while
    # the window itself is on screen, and the selection then lands
    # nowhere.
    window = app.get_active_window() if app else None

    def after():
        if window is None:
            return
        # The file manager may not have the new rows yet: try again a
        # few times, the last attempt without a delay.
        def attempt(left):
            now = folder_entries(folder)
            expected = (now - before) if now is not None else set()
            got = select_new(window, folder, before)
            if expected and got < len(expected) and left > 0:
                GLib.timeout_add(200, attempt, left - 1)
        attempt(5)

    spawn(binary, args, watch=after)


def is_archive(path):
    name = os.path.basename(path)
    if "." not in name:
        return False
    return name.rsplit(".", 1)[1].lower() in ARCHIVE_EXTENSIONS


def unquote(uri):
    from urllib.parse import unquote as _unquote

    return _unquote(uri[len("file://"):])


# The loader can be handed the same extension twice (a copy next to
# the packaged one); only the first instance then builds the menu, so
# the user still sees a single submenu.
_PRIMARY = None


class ZipBoxExtension(GObject.GObject, Nautilus.MenuProvider):
    # The GType name is derived from the module name otherwise, and
    # "zipbox.py" starts with a digit, which GType refuses.
    __gtype_name__ = "ZsNautilusMenuExtension"

    def __init__(self):
        super().__init__()
        global _PRIMARY
        if _PRIMARY is None:
            _PRIMARY = self

    def get_file_items(self, *args):
        if _PRIMARY is not self:
            return []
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
                    lambda: launch_and_select(
                        binary,
                        ["--extract-here"] + archives,
                        os.path.dirname(archives[0]),
                    ),
                )
            )
            submenu.append_item(
                self._item(
                    "extract-to-name",
                    T('Extract to "%s/"', '解压到“%s/”') % stem,
                    lambda: launch_and_select(
                        binary,
                        ["--extract-to-name"] + archives,
                        os.path.dirname(archives[0]),
                    ),
                )
            )
            submenu.append_item(
                self._item(
                    "extract-dialog",
                    T("Extract files...", "解压文件..."),
                    lambda: launch_and_select(
                        binary, ["--extract-dialog"] + archives,
                        os.path.dirname(archives[0]),
                    ),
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
                lambda: launch_and_select(
                    binary, ["--add-dialog"] + paths, os.path.dirname(paths[0])
                ),
            )
        )
        submenu.append_item(
            self._item(
                "add-7z",
                T('Add to "%s.7z"', '添加到“%s.7z”') % name,
                lambda: launch_and_select(
                    binary, ["--add-quick", "7z"] + paths,
                    os.path.dirname(paths[0]),
                ),
            )
        )
        submenu.append_item(
            self._item(
                "add-zip",
                T('Add to "%s.zip"', '添加到“%s.zip”') % name,
                lambda: launch_and_select(
                    binary, ["--add-quick", "zip"] + paths,
                    os.path.dirname(paths[0]),
                ),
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
                name="zipbox.crc",
                label=T("CRC SHA", "CRC SHA"),
                tip=T("Checksums", "校验值"),
            )
            item.set_submenu(crc)
            submenu.append_item(item)

        item = Nautilus.MenuItem(
            name="zipbox::top",
            label="zipbox",
            tip=T("Compress or extract with zipbox", "用 zipbox 压缩或解压"),
            icon="package-x-generic",
        )
        item.set_submenu(submenu)
        return [item]

    def get_background_items(self, *args):
        # Nothing on the folder background: the verbs act on the
        # selection, and a folder background has none.
        return []

    def _item(self, name, label, callback):
        item = Nautilus.MenuItem(name=f"zipbox::{name}", label=label, tip=label)

        def on_activate(_item):
            try:
                callback()
            except Exception as error:
                log(f"activate {name} raised: {error!r}")

        item.connect("activate", on_activate)
        return item
