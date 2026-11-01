#!/usr/bin/env python3
"""7zipShell integration for Nautilus (GNOME Files).

One "7zipShell" submenu in the context menu, the verbs of the Windows
7-Zip shell extension (see docs/7ZIP-FM-SPEC.md §8.2).  Every item runs
the 7zipShell binary in command line mode and reports the result in a
dialog, because a command line action has no window of its own and a
silent click looks like it did nothing.

An encrypted archive gets a password prompt and the action is retried
with it, the way the Windows extension works.  The work runs on a
background thread so a long extraction never blocks the file manager.
"""

import os
import shutil
import subprocess
import threading

import gi

gi.require_version("Nautilus", "4.0")
from gi.repository import GObject, Nautilus  # noqa: E402

BINARY = "/usr/bin/7zipShell"
ZENITY = "/usr/bin/zenity"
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


def find_zenity():
    """By its full name first: a file manager need not have a full PATH."""
    if os.path.isfile(ZENITY) and os.access(ZENITY, os.X_OK):
        return ZENITY
    return shutil.which("zenity")


def log(message):
    """Keeps a log of what the menu did, for when a dialog is missed.

    The time of every step goes in, and a password given on the command
    line is replaced with stars.
    """
    import time

    message = message.replace("--password ", "--password *** ")
    stamp = time.strftime("%H:%M:%S") + f".{int(time.time() * 100) % 100:02d}"
    try:
        os.makedirs(os.path.dirname(LOG), exist_ok=True)
        with open(LOG, "a") as handle:
            handle.write(f"[{stamp}] {message}\n")
    except OSError:
        pass


def report(title, body, error=False, binary=None):
    """Shows the result of an action.

    A dialog is used rather than a notification: a notification is easy
    to miss, and then the click looks like it did nothing at all.  The
    dialog of the binary itself comes first: it is an application
    window, which the window manager raises, while a system dialog tool
    can be left behind other windows.
    """
    body = body.strip() or T("Done", "完成")
    log(f"{title}: {body}")

    if binary:
        args = [binary, "--report"]
        if error:
            args.append("--error")
        args.append(body)
        try:
            subprocess.run(
                args,
                stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                timeout=3600,
            )
            return
        except (OSError, subprocess.TimeoutExpired):
            pass

    zenity = find_zenity()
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


def ask_password(title, binary, message):
    """Prompts for the password of an encrypted archive.

    The prompt of the binary itself comes first: it is a proper
    application window, which the window manager brings to the front,
    while a system dialog tool can end up behind other windows and
    surface only much later.  `message` is shown above the entry - it
    says "wrong password" on a retry.  Returns None when the user
    cancels.
    """
    log("asking for a password")
    try:
        done = subprocess.run(
            [binary, "--ask-password", message],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            timeout=3600,
        )
        if done.returncode == 0:
            answer = done.stdout.decode("utf-8", "replace").strip()
            log("password received")
            return answer
        if done.returncode == 1:
            log("password cancelled")
            return None
    except (OSError, subprocess.TimeoutExpired):
        pass

    # The binary could not show a window: fall back to zenity.
    zenity = find_zenity()
    if not zenity:
        return None
    try:
        done = subprocess.run(
            [
                zenity,
                "--entry",
                "--hide-text",
                f"--title={title}",
                f"--text={T('Password:', '密码：')}",
            ],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
        )
    except OSError:
        return None
    if done.returncode != 0:
        return None
    return done.stdout.decode("utf-8", "replace").strip()


def run_once(binary, args):
    """Runs one command and returns its combined output and exit code."""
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
        return f"{error}", 1
    except subprocess.TimeoutExpired:
        return T("timed out", "超时"), 1
    return done.stdout.decode("utf-8", "replace"), done.returncode


def launch(binary, args, title, report_result=True):
    """Runs the action on a background thread and reports the result."""

    def work():
        try:
            output, code = run_once(binary, args)

            # An encrypted archive asks for a password, and keeps asking
            # until one works or the user cancels - the way the Windows
            # extension behaves.
            message = T("Enter the password", "请输入密码")
            while code != 0 and "needs a password" in output:
                password = ask_password(title, binary, message)
                if password is None:
                    report(title, output, error=True, binary=binary)
                    return
                output, code = run_once(binary, ["--password", password] + args)
                # A retry that still asks means the password was wrong.
                message = T("Wrong password - try again", "密码错误，请重试")

            if not report_result:
                return
            if code == 0:
                report(title, output, binary=binary)
            else:
                report(
                    T("7zipShell failed", "7zipShell 出错"),
                    output[-600:],
                    error=True,
                    binary=binary,
                )
        except Exception as error:  # never lose a click without a word
            log(f"exception: {error!r}")
            report(
                T("7zipShell failed", "7zipShell 出错"),
                repr(error),
                error=True,
                binary=binary,
            )

    threading.Thread(target=work, daemon=True).start()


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
                # The window is the feedback: no result dialog here.
                submenu.append_item(
                    self._item(
                        "open",
                        T("Open archive", "打开压缩包"),
                        lambda: launch(binary, ["--open", paths[0]], "7zipShell",
                                       report_result=False),
                    )
                )
            stem = os.path.splitext(os.path.basename(archives[0]))[0]
            submenu.append_item(
                self._item(
                    "extract-here",
                    T("Extract Here", "解压到当前文件夹"),
                    lambda: launch(binary, ["--extract-here"] + archives, "7zipShell"),
                )
            )
            submenu.append_item(
                self._item(
                    "extract-to-name",
                    T('Extract to "%s/"', '解压到“%s/”') % stem,
                    lambda: launch(binary, ["--extract-to-name"] + archives, "7zipShell"),
                )
            )
            submenu.append_item(
                self._item(
                    "extract-dialog",
                    T("Extract files...", "解压文件..."),
                    lambda: launch(binary, ["--extract-dialog"] + archives, "7zipShell"),
                )
            )
            submenu.append_item(
                self._item(
                    "test",
                    T("Test archive", "测试压缩包"),
                    lambda: launch(binary, ["--test"] + archives, "7zipShell"),
                )
            )

        # ---- compress -------------------------------------------------
        name = os.path.splitext(os.path.basename(paths[0]))[0]
        submenu.append_item(
            self._item(
                "add",
                T("Add to archive...", "添加到压缩包..."),
                lambda: launch(binary, ["--add-dialog"] + paths, "7zipShell"),
            )
        )
        submenu.append_item(
            self._item(
                "add-7z",
                T('Add to "%s.7z"', '添加到“%s.7z”') % name,
                lambda: launch(binary, ["--add-quick", "7z"] + paths, "7zipShell"),
            )
        )
        submenu.append_item(
            self._item(
                "add-zip",
                T('Add to "%s.zip"', '添加到“%s.zip”') % name,
                lambda: launch(binary, ["--add-quick", "zip"] + paths, "7zipShell"),
            )
        )

        # ---- CRC SHA --------------------------------------------------
        if single and os.path.isfile(paths[0]):
            crc = Nautilus.Menu()
            for method, label, _ext in HASH_METHODS:
                crc.append_item(
                    self._item(
                        f"crc-{method}",
                        label,
                        lambda m=method: launch(
                            binary, ["--crc", m, paths[0]], "7zipShell"
                        ),
                    )
                )
            crc.append_item(
                self._item(
                    "crc-all",
                    "*",
                    lambda: launch(binary, ["--crc", "*", paths[0]], "7zipShell"),
                )
            )
            crc.append_item(
                self._item(
                    "crc-save",
                    T("SHA-256 -> file.sha256", "SHA-256 -> 文件.sha256"),
                    lambda: launch(
                        binary, ["--crc-save", "SHA256", paths[0]], "7zipShell"
                    ),
                )
            )
            crc.append_item(
                self._item(
                    "crc-check",
                    T("Checksum : Test", "校验值：测试"),
                    lambda: launch(binary, ["--crc-check", paths[0]], "7zipShell"),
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
            import traceback

            try:
                callback()
            except Exception:
                traceback.print_exc()
                log(f"activate {name} raised")

        item.connect("activate", on_activate)
        return item
