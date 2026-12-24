#!/usr/bin/env python3
"""Interaction tests for the dialogs and the task queue.

`smoke.py` checks that the window and a listing appear.  These scenarios
need a click, a second window, or a running job, so they get their own
script: an encrypted archive inside another archive must ask for the
inner password, a split set with a missing volume must offer the manual
first-volume chooser, cutting between two archives must move the entry,
Cancel must drop the tasks that wait behind the running one, and
Options ▸ File manager must install and remove the user's menus.

The queue and clipboard actions are invoked through the window actions
GTK exports on D-Bus (`org.gtk.Actions`).  The keyboard accelerators
would be closer to what a person does, but a bare Xvfb has no window
manager to give the window keyboard focus, so synthetic key events never
reach the application.
"""

from __future__ import annotations

import argparse
import os
import re
import shutil
import subprocess
import sys
import tempfile
import traceback
import time
import zipfile
from pathlib import Path

try:
    import gi

    gi.require_version("Atspi", "2.0")
    gi.require_version("Gio", "2.0")
    from gi.repository import Atspi, Gio, GLib
except Exception as error:  # noqa: BLE001
    print(f"interactions: Atspi is required ({error})", file=sys.stderr)
    raise SystemExit(2) from error


ROOT = Path(__file__).resolve().parents[2]


def start_keyring() -> None:
    exe = shutil.which("gnome-keyring-daemon")
    if not exe:
        return
    try:
        subprocess.run(
            [exe, "--unlock", "--components=secrets"],
            input=b"",
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            timeout=10,
            check=False,
        )
    except (OSError, subprocess.SubprocessError):
        pass


def seven_zip() -> str | None:
    return shutil.which("7zz") or shutil.which("7z")


def frames():
    desktop = Atspi.get_desktop(0)
    for index in range(desktop.get_child_count()):
        application = desktop.get_child_at_index(index)
        if application is None:
            continue
        for child_index in range(application.get_child_count()):
            node = application.get_child_at_index(child_index)
            if node is not None and node.get_role_name() == "frame":
                yield node


def frame_is_ours(frame, process) -> bool:
    if process is None:
        return True
    try:
        return frame.get_process_id() == process.pid
    except Exception:  # noqa: BLE001
        return False


def wait_frame(title_contains: str, timeout: float = 20.0, process=None):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        for frame in frames():
            if title_contains in (frame.get_name() or "") and frame_is_ours(
                frame, process
            ):
                return frame
        time.sleep(0.25)
    return None


def tree_text(frame) -> str:
    parts = []

    def walk(node, depth=0):
        try:
            parts.append(f"{'  ' * depth}{node.get_role_name()} | {node.get_name()}")
        except Exception:  # noqa: BLE001
            return
        try:
            count = node.get_child_count()
        except Exception:  # noqa: BLE001
            return
        for index in range(count):
            child = node.get_child_at_index(index)
            if child is not None:
                walk(child, depth + 1)

    walk(frame)
    return "\n".join(parts)


def find_nodes(node, predicate, found=None):
    if found is None:
        found = []
    try:
        if predicate(node):
            found.append(node)
    except Exception:  # noqa: BLE001
        return found
    try:
        count = node.get_child_count()
    except Exception:  # noqa: BLE001
        return found
    for index in range(count):
        child = node.get_child_at_index(index)
        if child is not None:
            find_nodes(child, predicate, found)
    return found


def labels(frame) -> list[str]:
    return [
        node.get_name() or ""
        for node in find_nodes(frame, lambda n: n.get_role_name() == "label")
    ]


def wait_label(title_contains: str, text: str, timeout: float = 20.0) -> bool:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        for frame in frames():
            if title_contains in (frame.get_name() or ""):
                if any(text in line for line in labels(frame)):
                    return True
        time.sleep(0.2)
    return False


def wait_for_text(
    title_contains: str, texts: list[str], timeout: float = 20.0, process=None
) -> bool:
    """Wait until every string shows up in the window's accessible tree."""
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        for frame in frames():
            if title_contains in (frame.get_name() or "") and frame_is_ours(
                frame, process
            ):
                tree = tree_text(frame)
                if all(text in tree for text in texts):
                    return True
        time.sleep(0.2)
    return False


def app_bus_name(process, bus, timeout: float = 5.0) -> str:
    """The unique session-bus name of this instance.

    The window allows several instances, so it does not own the
    well-known name; the PID picks the right unique name out.  The bus
    name appears shortly after the process starts, so wait for it
    instead of failing on the first look.
    """
    deadline = time.monotonic() + timeout
    while True:
        names = bus.call_sync(
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "ListNames",
            None,
            GLib.VariantType("(as)"),
            Gio.DBusCallFlags.NONE,
            -1,
            None,
        ).unpack()[0]
        for name in names:
            if not name.startswith(":"):
                continue
            try:
                pid = bus.call_sync(
                    "org.freedesktop.DBus",
                    "/org/freedesktop/DBus",
                    "org.freedesktop.DBus",
                    "GetConnectionUnixProcessID",
                    GLib.Variant("(s)", (name,)),
                    GLib.VariantType("(u)"),
                    Gio.DBusCallFlags.NONE,
                    -1,
                    None,
                ).unpack()[0]
            except GLib.Error:
                # A connection that just vanished is not ours.
                continue
            if pid == process.pid:
                return name
        return_code = process.poll()
        if return_code is not None:
            raise RuntimeError(
                f"zipbox exited with status {return_code} before answering on the session bus"
            )
        if time.monotonic() >= deadline:
            raise RuntimeError("the window is not on the session bus")
        time.sleep(0.1)


def activate(process, action: str, target: str | None = None) -> None:
    bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
    parameters = [GLib.Variant("s", target)] if target is not None else []
    bus.call_sync(
        app_bus_name(process, bus),
        "/com/github/syukugai/ZipBox/window/1",
        "org.gtk.Actions",
        "Activate",
        GLib.Variant("(sava{sv})", (action, parameters, {})),
        None,
        Gio.DBusCallFlags.NONE,
        -1,
        None,
    )
    time.sleep(0.4)


def launch(
    binary: Path,
    archive: Path | None,
    home: Path,
    seven: str | None,
    extra: dict[str, str] | None = None,
    config_text: str = "# zipbox settings\n",
):
    state = home.parent / f"{home.name}-state"
    state.mkdir(exist_ok=True)
    (state / "config" / "zipbox").mkdir(parents=True, exist_ok=True)
    (state / "config" / "zipbox" / "config.toml").write_text(
        config_text, encoding="utf-8"
    )
    env = os.environ.copy()
    env.update(
        {
            "HOME": str(home),
            "XDG_CONFIG_HOME": str(state / "config"),
            "XDG_CACHE_HOME": str(state / "cache"),
            "ZS_LANG": "en",
        }
    )
    if seven:
        env["SEVENZIP_GUI_BINARY"] = seven
    if extra:
        env.update(extra)
    # The log must not sit in the tested folder: the panels list every
    # visible entry, and one extra file moves every row below it.
    log = (home.parent / f"{home.name}-app.log").open("w", encoding="utf-8")
    arguments = [str(binary)]
    if archive is not None:
        arguments.append(str(archive))
    process = subprocess.Popen(
        arguments,
        env=env,
        cwd=str(ROOT),
        stdout=log,
        stderr=subprocess.STDOUT,
    )
    return process, log


def stop(process, log) -> None:
    if process.poll() is None:
        process.terminate()
    try:
        process.wait(timeout=10)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait(timeout=5)
    log.close()


def click(x: int, y: int) -> None:
    Atspi.generate_mouse_event(x, y, "b1d")
    Atspi.generate_mouse_event(x, y, "b1u")
    time.sleep(0.06)
    Atspi.generate_mouse_event(x, y, "b1d")
    Atspi.generate_mouse_event(x, y, "b1u")
    time.sleep(0.15)


def pointer_click(
    x: int, y: int, clicks: int = 1, button: int = 1
) -> None:
    """A real pointer click through XTest.

    AT-SPI's helper is tuned for its own double-click shorthand and can
    deliver a row activation more than once; moving the pointer and
    pressing the button is what the window really receives.
    """
    import ctypes
    import ctypes.util

    x11 = ctypes.CDLL(ctypes.util.find_library("X11"))
    xtst = ctypes.CDLL(ctypes.util.find_library("Xtst"))
    x11.XOpenDisplay.restype = ctypes.c_void_p
    x11.XOpenDisplay.argtypes = [ctypes.c_char_p]
    x11.XFlush.argtypes = [ctypes.c_void_p]
    x11.XCloseDisplay.argtypes = [ctypes.c_void_p]
    xtst.XTestFakeMotionEvent.argtypes = [
        ctypes.c_void_p,
        ctypes.c_int,
        ctypes.c_int,
        ctypes.c_int,
        ctypes.c_ulong,
    ]
    xtst.XTestFakeButtonEvent.argtypes = [
        ctypes.c_void_p,
        ctypes.c_uint,
        ctypes.c_int,
        ctypes.c_ulong,
    ]
    display = x11.XOpenDisplay(None)
    if not display:
        raise RuntimeError("cannot open the X display for a click")
    try:
        # Earlier AT-SPI clicks can leave a synthetic button pressed;
        # clear those before pressing a button ourselves.
        for stale in (1, 2, 3):
            xtst.XTestFakeButtonEvent(display, stale, 0, 0)
        xtst.XTestFakeMotionEvent(display, -1, x, y, 0)
        x11.XFlush(display)
        time.sleep(0.15)
        for _ in range(clicks):
            xtst.XTestFakeButtonEvent(display, button, 1, 0)
            x11.XFlush(display)
            time.sleep(0.03)
            xtst.XTestFakeButtonEvent(display, button, 0, 0)
            x11.XFlush(display)
            time.sleep(0.06)
    finally:
        x11.XCloseDisplay(display)


def pointer_button(x: int, y: int, button: int, pressed: bool) -> None:
    """Hold or release one pointer button at a place on the X display."""
    import ctypes
    import ctypes.util

    x11 = ctypes.CDLL(ctypes.util.find_library("X11"))
    xtst = ctypes.CDLL(ctypes.util.find_library("Xtst"))
    x11.XOpenDisplay.restype = ctypes.c_void_p
    x11.XOpenDisplay.argtypes = [ctypes.c_char_p]
    x11.XFlush.argtypes = [ctypes.c_void_p]
    x11.XCloseDisplay.argtypes = [ctypes.c_void_p]
    xtst.XTestFakeMotionEvent.argtypes = [
        ctypes.c_void_p,
        ctypes.c_int,
        ctypes.c_int,
        ctypes.c_int,
        ctypes.c_ulong,
    ]
    xtst.XTestFakeButtonEvent.argtypes = [
        ctypes.c_void_p,
        ctypes.c_uint,
        ctypes.c_int,
        ctypes.c_ulong,
    ]
    display = x11.XOpenDisplay(None)
    if not display:
        raise RuntimeError("cannot open the X display for a click")
    try:
        xtst.XTestFakeMotionEvent(display, -1, x, y, 0)
        x11.XFlush(display)
        time.sleep(0.12)
        xtst.XTestFakeButtonEvent(display, button, 1 if pressed else 0, 0)
        x11.XFlush(display)
        time.sleep(0.2)
    finally:
        x11.XCloseDisplay(display)


def press_escape() -> None:
    """Send Escape through XTest to close a popup menu."""
    import ctypes
    import ctypes.util

    x11 = ctypes.CDLL(ctypes.util.find_library("X11"))
    xtst = ctypes.CDLL(ctypes.util.find_library("Xtst"))
    x11.XOpenDisplay.restype = ctypes.c_void_p
    x11.XOpenDisplay.argtypes = [ctypes.c_char_p]
    x11.XFlush.argtypes = [ctypes.c_void_p]
    x11.XCloseDisplay.argtypes = [ctypes.c_void_p]
    xtst.XTestFakeKeyEvent.argtypes = [
        ctypes.c_void_p,
        ctypes.c_uint,
        ctypes.c_int,
        ctypes.c_ulong,
    ]
    display = x11.XOpenDisplay(None)
    if not display:
        return
    try:
        xtst.XTestFakeKeyEvent(display, 9, 1, 0)
        xtst.XTestFakeKeyEvent(display, 9, 0, 0)
        x11.XFlush(display)
        time.sleep(0.5)
    finally:
        x11.XCloseDisplay(display)


def click_with_modifier(x: int, y: int, modifier: str) -> None:
    """Left click while holding Ctrl or Shift through XTest."""
    import ctypes
    import ctypes.util

    x11 = ctypes.CDLL(ctypes.util.find_library("X11"))
    xtst = ctypes.CDLL(ctypes.util.find_library("Xtst"))
    x11.XOpenDisplay.restype = ctypes.c_void_p
    x11.XOpenDisplay.argtypes = [ctypes.c_char_p]
    x11.XStringToKeysym.restype = ctypes.c_ulong
    x11.XStringToKeysym.argtypes = [ctypes.c_char_p]
    x11.XKeysymToKeycode.restype = ctypes.c_uint
    x11.XKeysymToKeycode.argtypes = [ctypes.c_void_p, ctypes.c_ulong]
    x11.XFlush.argtypes = [ctypes.c_void_p]
    x11.XCloseDisplay.argtypes = [ctypes.c_void_p]
    xtst.XTestFakeKeyEvent.argtypes = [
        ctypes.c_void_p,
        ctypes.c_uint,
        ctypes.c_int,
        ctypes.c_ulong,
    ]
    display = x11.XOpenDisplay(None)
    if not display:
        raise RuntimeError("cannot open the X display for a click")
    names = {"ctrl": b"Control_L", "shift": b"Shift_L"}
    keysym = x11.XStringToKeysym(names[modifier])
    keycode = x11.XKeysymToKeycode(display, keysym)
    try:
        if keycode:
            xtst.XTestFakeKeyEvent(display, keycode, 1, 0)
            x11.XFlush(display)
            time.sleep(0.05)
        pointer_click(x, y)
        if keycode:
            xtst.XTestFakeKeyEvent(display, keycode, 0, 0)
            x11.XFlush(display)
            time.sleep(0.1)
    finally:
        x11.XCloseDisplay(display)


def drag(
    source: tuple[int, int],
    dest: tuple[int, int],
    shift: bool = False,
    button: int = 1,
) -> None:
    """Press at source, move to dest in small steps, then release.

    XTest drives the pointer directly because the AT-SPI mouse helper
    only sends clicks, and a drag needs a held button across motion.
    """
    import ctypes
    import ctypes.util

    x11 = ctypes.CDLL(ctypes.util.find_library("X11"))
    xtst = ctypes.CDLL(ctypes.util.find_library("Xtst"))
    x11.XOpenDisplay.restype = ctypes.c_void_p
    x11.XOpenDisplay.argtypes = [ctypes.c_char_p]
    x11.XStringToKeysym.restype = ctypes.c_ulong
    x11.XStringToKeysym.argtypes = [ctypes.c_char_p]
    x11.XKeysymToKeycode.restype = ctypes.c_uint
    x11.XKeysymToKeycode.argtypes = [ctypes.c_void_p, ctypes.c_ulong]
    x11.XFlush.argtypes = [ctypes.c_void_p]
    x11.XCloseDisplay.argtypes = [ctypes.c_void_p]
    xtst.XTestFakeMotionEvent.argtypes = [
        ctypes.c_void_p,
        ctypes.c_int,
        ctypes.c_int,
        ctypes.c_int,
        ctypes.c_ulong,
    ]
    xtst.XTestFakeButtonEvent.argtypes = [
        ctypes.c_void_p,
        ctypes.c_uint,
        ctypes.c_int,
        ctypes.c_ulong,
    ]
    xtst.XTestFakeKeyEvent.argtypes = [
        ctypes.c_void_p,
        ctypes.c_uint,
        ctypes.c_int,
        ctypes.c_ulong,
    ]
    display = x11.XOpenDisplay(None)
    if not display:
        raise RuntimeError("cannot open the X display for a drag")

    def motion(x: int, y: int) -> None:
        xtst.XTestFakeMotionEvent(display, -1, x, y, 0)
        x11.XFlush(display)

    try:
        shift_code = x11.XKeysymToKeycode(display, x11.XStringToKeysym(b"Shift_L"))
        # AT-SPI clicks in the earlier cases can leave the synthetic
        # button pressed; clear it before pressing for our own drag.
        for stale in (1, 2, 3):
            xtst.XTestFakeButtonEvent(display, stale, 0, 0)
        x11.XFlush(display)
        motion(*source)
        time.sleep(0.2)
        if shift and shift_code:
            xtst.XTestFakeKeyEvent(display, shift_code, 1, 0)
            x11.XFlush(display)
            time.sleep(0.1)
        xtst.XTestFakeButtonEvent(display, button, 1, 0)
        x11.XFlush(display)
        time.sleep(0.1)
        for index in range(1, 21):
            x = int(source[0] + (dest[0] - source[0]) * index / 20)
            y = int(source[1] + (dest[1] - source[1]) * index / 20)
            motion(x, y)
            time.sleep(0.02)
        time.sleep(0.25)
        xtst.XTestFakeButtonEvent(display, button, 0, 0)
        x11.XFlush(display)
        time.sleep(0.1)
        if shift and shift_code:
            xtst.XTestFakeKeyEvent(display, shift_code, 0, 0)
            x11.XFlush(display)
    finally:
        x11.XCloseDisplay(display)


def password_case(binary: Path, base: Path, seven: str) -> list[str]:
    work = base / "password"
    work.mkdir(parents=True)
    (work / "a.txt").write_text("secret", encoding="utf-8")

    inner = work / "inner.7z"
    subprocess.run(
        [seven, "a", "-psecret", "-mhe=on", "-bso0", "-bsp0", str(inner), "a.txt"],
        cwd=work,
        check=True,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    outer = work / "outer.zip"
    subprocess.run(
        [seven, "a", "-bso0", "-bsp0", str(outer), "inner.7z"],
        cwd=work,
        check=True,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )

    process, log = launch(binary, outer, work, seven)
    errors = []
    try:
        main = wait_frame("zipbox")
        if main is None:
            return ["password: no main window"]
        time.sleep(1.5)
        # The archive has one entry; the second row (after "..") is it.
        click(300, 270)
        dialog = wait_frame("Password required", 10)
        if dialog is None:
            return ["password: the password dialog did not appear"]
        text = tree_text(dialog)
        if "inner.7z" not in text:
            errors.append("password: the dialog does not name the inner archive")
        if "Enter the password" not in text:
            errors.append("password: the dialog has no prompt")
    finally:
        stop(process, log)
    return errors


def volume_case(binary: Path, base: Path, seven: str) -> list[str]:
    work = base / "volume"
    work.mkdir(parents=True)
    (work / "big.bin").write_bytes(os.urandom(3 * 1024 * 1024))
    archive = work / "split.7z"
    subprocess.run(
        [seven, "a", "-bso0", "-bsp0", "-v1m", str(archive), "big.bin"],
        cwd=work,
        check=True,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    missing = work / "split.7z.002"
    missing.unlink()

    process, log = launch(binary, work / "split.7z.001", work, seven)
    errors = []
    try:
        dialog = wait_frame("Missing volume", 20)
        if dialog is None:
            return ["volume: the missing-volume dialog did not appear"]
        text = tree_text(dialog)
        if "split.7z.002" not in text:
            errors.append("volume: the dialog does not name the missing file")
        if "Open Archive" not in text:
            errors.append("volume: the dialog has no manual chooser")
    finally:
        stop(process, log)
    return errors


def hierarchy_case(binary: Path, home: Path, seven: str) -> list[str]:
    """Archive rows are folded to the current folder like a directory."""
    errors = []
    work = home.parent / "hierarchy"
    work.mkdir(parents=True)
    archive = home / "nested.zip"
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as zf:
        zf.writestr(".secret.txt", "secret")
        zf.writestr(".hidden/inside.txt", "hidden")
        zf.writestr("root.txt", "root")
        zf.writestr("docs/manual.txt", "manual")
        zf.writestr("docs/guide/intro.txt", "intro")
    process, log = launch(binary, archive, home, seven)
    try:
        if wait_frame("zipbox", process=process) is None:
            return ["hierarchy: no main window"]
        if not wait_for_text(
            "zipbox", ["docs/", "root.txt"], process=process
        ):
            return ["hierarchy: the archive root is not folded to one level"]
        tree = tree_text(wait_frame("zipbox", process=process))
        for absent in (
            "manual.txt",
            "guide/",
            "intro.txt",
            ".secret.txt",
            ".hidden/",
        ):
            if absent in tree:
                errors.append(f"hierarchy: {absent} is visible at the archive root")

        # Rows are sorted folders first: "..", docs/, root.txt.  A
        # double click enters docs and shows only its children.
        time.sleep(0.5)
        pointer_click(300, 270, clicks=2)
        if not wait_for_text(
            "zipbox", ["manual.txt", "guide/"], process=process
        ):
            errors.append("hierarchy: the folder did not open")
        else:
            tree = tree_text(wait_frame("zipbox", process=process))
            if "root.txt" in tree:
                errors.append("hierarchy: the parent file stayed in the folder")
            if "intro.txt" in tree:
                errors.append("hierarchy: a grandchild is visible in docs")

            # "..", guide/, manual.txt: enter guide.
            time.sleep(0.3)
            pointer_click(300, 270, clicks=2)
            if not wait_for_text("zipbox", ["intro.txt"], process=process):
                errors.append("hierarchy: the nested folder did not open")
            else:
                tree = tree_text(wait_frame("zipbox", process=process))
                if "manual.txt" in tree:
                    errors.append("hierarchy: the sibling stayed in guide")
                activate(process, "up")
                if not wait_for_text(
                    "zipbox", ["manual.txt", "guide/"], process=process
                ):
                    errors.append("hierarchy: Up did not return to docs")
                activate(process, "up")
                if not wait_for_text(
                    "zipbox", ["docs/", "root.txt"], process=process
                ):
                    errors.append("hierarchy: Up did not return to the archive root")
    finally:
        stop(process, log)
    return errors


def restore_archive_case(binary: Path, home: Path, seven: str) -> list[str]:
    """An archive saved as a panel path opens as an archive again."""
    errors = []
    work = home.parent / "restore-archive"
    work.mkdir(parents=True)
    scenario_home = work / "home"
    scenario_home.mkdir()
    left_archive = work / "left.zip"
    right_archive = work / "right.zip"
    with zipfile.ZipFile(left_archive, "w", zipfile.ZIP_DEFLATED) as zf:
        zf.writestr("left.txt", "left")
    with zipfile.ZipFile(right_archive, "w", zipfile.ZIP_DEFLATED) as zf:
        zf.writestr("right.txt", "right")
    config = (
        "# zipbox settings\n"
        f'left_folder = "{left_archive}"\n'
        f'right_folder = "{right_archive}"\n'
    )
    process, log = launch(binary, None, scenario_home, seven, None, config)
    try:
        if wait_frame("zipbox", process=process) is None:
            return ["restore-archive: no main window"]
        if not wait_for_text("zipbox", ["left.txt", "right.txt"], process=process):
            return ["restore-archive: saved archives did not open"]
        tree = tree_text(wait_frame("zipbox", process=process))
        if "left.txt" not in tree or "right.txt" not in tree:
            errors.append("restore-archive: archive entries are missing")
    finally:
        stop(process, log)
    return errors


def hidden_toggle_case(binary: Path, home: Path, seven: str) -> list[str]:
    """Each panel has its own hidden-files switch at its bottom."""
    errors = []
    work = home.parent / "hidden-toggle"
    work.mkdir(parents=True)
    scenario_home = work / "home"
    scenario_home.mkdir()
    left = work / "left"
    right = work / "right"
    left.mkdir()
    right.mkdir()
    (left / "visible.txt").write_text("visible")
    (left / ".left-secret").write_text("secret")
    (right / ".right-secret").write_text("secret")
    config = (
        "# zipbox settings\n"
        f'left_folder = "{left}"\n'
        f'right_folder = "{right}"\n'
        "show_hidden = false\n"
    )
    process, log = launch(binary, None, scenario_home, seven, None, config)
    try:
        if wait_frame("zipbox", process=process) is None:
            return ["hidden-toggle: no main window"]
        if not wait_for_text("zipbox", ["visible.txt"], process=process):
            return ["hidden-toggle: fixture is missing"]
        frame = wait_frame("zipbox", process=process)
        tree = tree_text(frame)
        if ".left-secret" in tree or ".right-secret" in tree:
            errors.append("hidden-toggle: hidden files showed before the switch")
        toggles = find_nodes(
            frame,
            lambda node: node.get_role_name() == "toggle button"
            and node.get_name() == "Show Hidden Files",
        )
        if len(toggles) != 2:
            errors.append(
                f"hidden-toggle: expected one switch per panel, got {len(toggles)}"
            )
            return errors
        toggles[0].do_action(0)
        if not wait_for_text("zipbox", [".left-secret"], process=process):
            errors.append("hidden-toggle: left panel did not reveal hidden files")
        deadline = time.monotonic() + 2.0
        while time.monotonic() < deadline:
            if ".right-secret" in tree_text(wait_frame("zipbox", process=process)):
                errors.append("hidden-toggle: left switch changed the right panel")
                break
            time.sleep(0.1)
        toggles[0].do_action(0)
        deadline = time.monotonic() + 4.0
        while time.monotonic() < deadline:
            if ".left-secret" not in tree_text(wait_frame("zipbox", process=process)):
                break
            time.sleep(0.1)
        else:
            errors.append("hidden-toggle: left switch did not hide hidden files again")
    finally:
        stop(process, log)
    return errors


def selection_case(binary: Path, home: Path, seven: str) -> list[str]:
    """One click selects one row; Ctrl and Shift left clicks add rows."""
    errors = []
    work = home.parent / "selection"
    left = work / "left"
    right = work / "right"
    scenario_home = work / "home"
    left.mkdir(parents=True)
    right.mkdir()
    scenario_home.mkdir()
    for name in ("a.txt", "b.txt", "c.txt"):
        (left / name).write_text(name, encoding="utf-8")
    config = (
        "# zipbox settings\n"
        f'left_folder = "{left}"\n'
        f'right_folder = "{right}"\n'
    )
    process, log = launch(binary, None, scenario_home, seven, None, config)

    def selected() -> set[str]:
        frame = wait_frame("zipbox", process=process)
        if frame is None:
            return set()
        chosen = set()
        for row in find_nodes(frame, lambda node: node.get_role_name() == "table row"):
            try:
                name = row.get_name() or ""
                if ".txt" in name and row.get_state_set().contains(
                    Atspi.StateType.SELECTED
                ):
                    chosen.add(name.split()[0])
            except Exception:  # noqa: BLE001
                continue
        return chosen

    def menu_count() -> int:
        frame = wait_frame("zipbox", process=process)
        return len(find_nodes(frame, lambda node: node.get_role_name() == "menu"))

    def wait_until(check, timeout: float = 5.0) -> bool:
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            if check():
                return True
            time.sleep(0.1)
        return False

    try:
        if wait_frame("zipbox", process=process) is None:
            return ["selection: no main window"]
        if not wait_for_text(
            "zipbox", ["a.txt", "b.txt", "c.txt"], process=process
        ):
            return ["selection: fixture is missing"]
        time.sleep(0.5)
        # Rows: a around y270, b around y300, c around y338.
        pointer_click(300, 270)
        if not wait_until(lambda: selected() == {"a.txt"}):
            errors.append("selection: one click did not select a.txt")
        pointer_click(300, 300)
        if not wait_until(lambda: selected() == {"b.txt"}):
            errors.append("selection: one click did not replace selection with b.txt")
        click_with_modifier(300, 270, "ctrl")
        if not wait_until(lambda: selected() == {"a.txt", "b.txt"}):
            errors.append("selection: Ctrl+click did not add a.txt")
        click_with_modifier(300, 270, "ctrl")
        if not wait_until(lambda: selected() == {"b.txt"}):
            errors.append("selection: Ctrl+click did not toggle a.txt off")
        pointer_click(300, 270)
        if not wait_until(lambda: selected() == {"a.txt"}):
            errors.append("selection: plain click after Ctrl did not select only a.txt")
        click_with_modifier(300, 300, "shift")
        if not wait_until(
            lambda: {"a.txt", "b.txt"}.issubset(selected())
        ):
            errors.append("selection: Shift+click did not add b.txt")
        pointer_click(300, 338)
        if not wait_until(lambda: selected() == {"c.txt"}):
            errors.append("selection: plain click did not replace a multi-selection")

        # Clicking another row while a context menu is open both closes
        # the menu and selects the clicked row in one press.
        pointer_click(300, 300, button=3)
        if not wait_until(lambda: menu_count() == 1 and selected() == {"b.txt"}):
            errors.append("selection: context menu did not open on b.txt")
        pointer_click(300, 270)
        if not wait_until(lambda: menu_count() == 0 and selected() == {"a.txt"}):
            errors.append("selection: left click through menu did not select a.txt once")

        pointer_click(300, 300, button=3)
        if not wait_until(lambda: menu_count() == 1 and selected() == {"b.txt"}):
            errors.append("selection: second context menu did not open on b.txt")
        pointer_click(300, 270, button=3)
        if not wait_until(lambda: selected() == {"a.txt"}):
            errors.append("selection: right click through menu did not select a.txt once")
    finally:
        stop(process, log)
    return errors


def right_click_case(binary: Path, home: Path, seven: str) -> list[str]:
    """Right press selects at once; release opens the menu for that target."""
    errors = []
    work = home.parent / "right-click"
    work.mkdir(parents=True)

    def start_fixture(name: str):
        base = work / name
        left = base / "left"
        right = base / "right"
        scenario_home = base / "home"
        left.mkdir(parents=True)
        right.mkdir()
        scenario_home.mkdir()
        (left / "a.txt").write_text("a", encoding="utf-8")
        (right / "dest").mkdir()
        config = (
            "# zipbox settings\n"
            f'left_folder = "{left}"\n'
            f'right_folder = "{right}"\n'
        )
        process, log = launch(binary, None, scenario_home, seven, None, config)
        if wait_frame("zipbox", process=process) is None:
            stop(process, log)
            return None
        if not wait_for_text("zipbox", ["a.txt", "dest/"], process=process):
            stop(process, log)
            return None
        time.sleep(0.5)
        return process, log

    def selected_count(process) -> int:
        tree = tree_text(wait_frame("zipbox", process=process))
        return sum(
            int(first)
            for first, _ in re.findall(r"(\d+) / (\d+) object\(s\) selected", tree)
        )

    def menu_count(process) -> int:
        frame = wait_frame("zipbox", process=process)
        return len(find_nodes(frame, lambda node: node.get_role_name() == "menu"))

    def wait_until(check, timeout: float = 5.0) -> bool:
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            if check():
                return True
            time.sleep(0.1)
        return False

    def check_target(name: str, x: int, y: int, preselect: bool) -> None:
        started = start_fixture(name)
        if started is None:
            errors.append(f"right-click: {name} fixture did not start")
            return
        process, log = started
        try:
            if selected_count(process) != 0:
                errors.append(f"right-click: {name}: unexpected initial selection")
            if preselect:
                pointer_click(300, 270)
                if not wait_until(lambda: selected_count(process) == 1):
                    errors.append(f"right-click: {name}: preselect failed")
            # A right press selects (or, on blank space, clears) before
            # the button is released.
            pointer_button(x, y, 3, True)
            wanted = 0 if name == "blank" else 1
            if not wait_until(lambda: selected_count(process) == wanted):
                errors.append(
                    f"right-click: {name}: right press did not update the selection"
                )
            if menu_count(process) != 0:
                errors.append(f"right-click: {name}: menu opened before release")
            pointer_button(x, y, 3, False)
            if not wait_until(lambda: menu_count(process) == 1):
                errors.append(f"right-click: {name}: menu did not open on release")
        finally:
            stop(process, log)

    # Blank space clears a selection made earlier and opens its menu on
    # release.  Separate runs keep one open menu from grabbing the next
    # press in the headless X server.
    check_target("blank", 300, 520, preselect=True)
    check_target("file", 300, 270, preselect=False)
    check_target("folder", 900, 270, preselect=False)
    return errors


def clipboard_context_case(binary: Path, home: Path, seven: str) -> list[str]:
    """Paste from the folder row menu targets that folder."""
    errors = []
    work = home.parent / "clipboard-context"
    left = work / "left"
    right = work / "right"
    scenario_home = work / "home"
    left.mkdir(parents=True)
    right.mkdir()
    scenario_home.mkdir()
    (left / "a.txt").write_text("new-a", encoding="utf-8")
    (left / "b.txt").write_text("new-b", encoding="utf-8")
    dest = right / "dest"
    dest.mkdir()
    config = (
        "# zipbox settings\n"
        f'left_folder = "{left}"\n'
        f'right_folder = "{right}"\n'
    )
    process, log = launch(binary, None, scenario_home, seven, None, config)
    try:
        if wait_frame("zipbox", process=process) is None:
            return ["clipboard-context: no main window"]
        if not wait_for_text("zipbox", ["a.txt", "b.txt", "dest/"]):
            return ["clipboard-context: the fixture is not listed"]
        time.sleep(0.5)
        # Left rows: "..", a.txt, b.txt.  Copy a.txt into the right
        # panel's dest folder through the parameterized row action.
        pointer_click(300, 270)
        activate(process, "clip-copy")
        if not wait_label("zipbox", "Copied 1 item(s) to the clipboard."):
            errors.append("clipboard-context: copy did not reach the clipboard")
        # Clicking the folder row in the right panel makes that panel
        # active; the row's Paste action names that folder as target.
        pointer_click(900, 270)
        activate(process, "clip-paste-into", "dest")
        if not wait_file_text(dest / "a.txt", "new-a"):
            errors.append("clipboard-context: copy did not land in dest")
        if not wait_file_text(left / "a.txt", "new-a"):
            errors.append("clipboard-context: copy removed the source")

        pointer_click(300, 288)
        activate(process, "clip-cut")
        if not wait_label("zipbox", "Cut 1 item(s) to the clipboard."):
            errors.append("clipboard-context: cut did not reach the clipboard")
        pointer_click(900, 270)
        activate(process, "clip-paste-into", "dest")
        if not wait_file_text(dest / "b.txt", "new-b"):
            errors.append("clipboard-context: cut did not land in dest")
        if not wait_file_missing(left / "b.txt"):
            errors.append("clipboard-context: cut left the source behind")
    finally:
        stop(process, log)
    return errors


def archive_entries(seven: str, archive: Path) -> list[str]:
    output = subprocess.run(
        [seven, "l", "-slt", "-ba", "--", str(archive)],
        check=True,
        capture_output=True,
        text=True,
    ).stdout
    return [
        line.split("=", 1)[1].strip()
        for line in output.splitlines()
        if line.startswith("Path = ")
    ]


def wait_for_entries(
    seven: str, archive: Path, wanted: str, present: bool, timeout: float = 25.0
) -> bool:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        try:
            names = archive_entries(seven, archive)
        except subprocess.SubprocessError:
            names = []
        if (wanted in names) == present:
            return True
        time.sleep(0.25)
    return False


def cut_case(binary: Path, home: Path, seven: str) -> list[str]:
    """Ctrl+X in one archive, paste in another: the entry moves."""
    work = home.parent / "cut"
    work.mkdir(parents=True, exist_ok=True)
    source_dir = work / "source"
    source_dir.mkdir(exist_ok=True)
    for index in range(3):
        (source_dir / f"one{index}.txt").write_text("one", encoding="utf-8")
    source = home / "source.7z"
    subprocess.run(
        [seven, "a", "-bso0", "-bsp0", str(source), "."],
        cwd=source_dir,
        check=True,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    (work / "base.txt").write_text("base", encoding="utf-8")
    target = home / "target.7z"
    subprocess.run(
        [seven, "a", "-bso0", "-bsp0", str(target), "base.txt"],
        cwd=work,
        check=True,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    (work / "base.txt").unlink()

    process, log = launch(binary, source, home, seven)
    errors = []
    try:
        if wait_frame("zipbox") is None:
            return ["cut: no main window"]
        time.sleep(1.0)
        # The right panel lists the folder: "..", source.7z, target.7z.
        # The third row opens the target archive.  The archive already
        # holds base.txt on disk, so wait for it to appear in the window
        # instead of checking the file.
        click(900, 306)
        if wait_frame("zipbox") is None or not wait_for_text(
            "zipbox", ["base.txt"]
        ):
            return ["cut: the target archive did not open"]

        # The left panel holds the archive: "..", one0, one1, one2.
        if not wait_for_text("zipbox", ["one0.txt", "one1.txt"]):
            return ["cut: the source archive is not shown"]
        click(300, 270)
        activate(process, "clip-cut")
        if not wait_label("zipbox", "Cut 1 item(s) to the clipboard."):
            errors.append("cut: the Cut action did not take the entry")

        # The right archive now shows "..", base.txt; click it so the
        # right panel is active, then paste.
        click(900, 270)
        activate(process, "clip-paste")
        if not wait_for_entries(seven, target, "one0.txt", True):
            errors.append("cut: the entry did not arrive in the target")
        if not wait_for_entries(seven, source, "one0.txt", False):
            errors.append("cut: the entry was left behind in the source")
        if not wait_for_entries(seven, target, "base.txt", True):
            errors.append("cut: the target lost the file it already had")
        if not wait_for_entries(seven, source, "one1.txt", True):
            errors.append("cut: the source lost the entries it kept")
    finally:
        stop(process, log)
    return errors


def wait_file_without(path: Path, text: str, timeout: float = 10.0) -> bool:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        try:
            if text not in path.read_text(encoding="utf-8"):
                return True
        except OSError:
            return True
        time.sleep(0.15)
    return False


def wait_file_text(path: Path, text: str, timeout: float = 10.0) -> bool:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        try:
            if path.read_text(encoding="utf-8") == text:
                return True
        except OSError:
            pass
        time.sleep(0.15)
    return False


def wait_file_missing(path: Path, timeout: float = 10.0) -> bool:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if not path.exists():
            return True
        time.sleep(0.15)
    return False


def conflict_case(binary: Path, base: Path, seven: str) -> list[str]:
    """Pasting onto an existing file asks Overwrite / Rename / Cancel."""
    errors = []
    for choice in ("Overwrite", "Rename", "Cancel"):
        work = base / f"conflict-{choice.lower()}"
        left = work / "left"
        right = work / "right"
        home = work / "home"
        left.mkdir(parents=True)
        right.mkdir()
        home.mkdir()
        (left / "a.txt").write_text("new", encoding="utf-8")
        (right / "a.txt").write_text("old", encoding="utf-8")
        config = (
            "# zipbox settings\n"
            f'left_folder = "{left}"\n'
            f'right_folder = "{right}"\n'
        )
        process, log = launch(binary, None, home, seven, None, config)
        try:
            if wait_frame("zipbox") is None:
                errors.append(f"conflict/{choice}: no main window")
                continue
            if not wait_for_text("zipbox", ["a.txt"]):
                errors.append(f"conflict/{choice}: the file is not listed")
                continue
            time.sleep(0.5)
            # First row is "..", the file is the second row of each panel.
            click(300, 270)
            activate(process, "clip-copy")
            if not wait_label("zipbox", "Copied 1 item(s) to the clipboard."):
                errors.append(f"conflict/{choice}: copy did not reach the clipboard")
            click(900, 270)
            activate(process, "clip-paste")
            dialog = wait_frame("Confirm file replace", 10)
            if dialog is None:
                errors.append(f"conflict/{choice}: the conflict dialog did not appear")
                continue
            tree = tree_text(dialog)
            for button in ("Overwrite", "Rename", "Cancel"):
                if button not in tree:
                    errors.append(f"conflict/{choice}: the dialog has no {button} button")
            if "Skip" in tree:
                errors.append(f"conflict/{choice}: the local dialog offers Skip")
            buttons = find_nodes(
                dialog,
                lambda node: node.get_role_name() == "push button"
                and (node.get_name() or "") == choice,
            )
            if not buttons:
                errors.append(f"conflict/{choice}: cannot press {choice}")
                continue
            buttons[0].do_action(0)
            if choice == "Overwrite":
                if not wait_file_text(right / "a.txt", "new"):
                    errors.append("conflict/Overwrite: the target was not replaced")
                if (right / "a (1).txt").exists():
                    errors.append("conflict/Overwrite: a renamed copy appeared")
            elif choice == "Rename":
                if not wait_file_text(right / "a (1).txt", "new"):
                    errors.append("conflict/Rename: the renamed copy did not appear")
                if not wait_file_text(right / "a.txt", "old"):
                    errors.append("conflict/Rename: the old target changed")
            else:
                if not wait_label("zipbox", "Cancelled", 10):
                    errors.append("conflict/Cancel: the status does not say Cancelled")
                time.sleep(0.5)
                if (right / "a.txt").read_text(encoding="utf-8") != "old":
                    errors.append("conflict/Cancel: the target changed")
                if (right / "a (1).txt").exists():
                    errors.append("conflict/Cancel: a copy was written")
        finally:
            stop(process, log)

    # Cutting and pasting is a move: Rename must keep the old target and
    # move the source to a free name, leaving the source folder empty.
    work = base / "conflict-move-rename"
    left = work / "left"
    right = work / "right"
    home = work / "home"
    left.mkdir(parents=True)
    right.mkdir()
    home.mkdir()
    (left / "a.txt").write_text("new", encoding="utf-8")
    (right / "a.txt").write_text("old", encoding="utf-8")
    config = (
        "# zipbox settings\n"
        f'left_folder = "{left}"\n'
        f'right_folder = "{right}"\n'
    )
    process, log = launch(binary, None, home, seven, None, config)
    try:
        if wait_frame("zipbox") is None:
            errors.append("conflict/move: no main window")
        elif not wait_for_text("zipbox", ["a.txt"]):
            errors.append("conflict/move: the file is not listed")
        else:
            time.sleep(0.5)
            click(300, 270)
            activate(process, "clip-cut")
            if not wait_label("zipbox", "Cut 1 item(s) to the clipboard."):
                errors.append("conflict/move: cut did not reach the clipboard")
            click(900, 270)
            activate(process, "clip-paste")
            dialog = wait_frame("Confirm file replace", 10)
            if dialog is None:
                errors.append("conflict/move: the conflict dialog did not appear")
            else:
                buttons = find_nodes(
                    dialog,
                    lambda node: node.get_role_name() == "push button"
                    and (node.get_name() or "") == "Rename",
                )
                if not buttons:
                    errors.append("conflict/move: cannot press Rename")
                else:
                    buttons[0].do_action(0)
                    if not wait_file_text(right / "a (1).txt", "new"):
                        errors.append("conflict/move: the renamed copy did not appear")
                    if not wait_file_text(right / "a.txt", "old"):
                        errors.append("conflict/move: the old target changed")
                    if not wait_file_missing(left / "a.txt"):
                        errors.append("conflict/move: the source was not moved")
    finally:
        stop(process, log)
    return errors


def drag_case(binary: Path, home: Path, seven: str) -> list[str]:
    """Dragging local files copies them; Shift and the right-button menu
    move them instead; the right-button menu also offers Cancel."""
    errors = []
    scenarios = [
        # name, shift, right_button, answer, conflict
        ("copy", False, False, "", False),
        ("shift-move", True, False, "", False),
        ("shift-move-conflict", True, False, "", True),
        ("right-copy", False, True, "Copy here", False),
        ("right-move", False, True, "Move here", False),
        ("right-move-into-folder", False, True, "Move here", False),
        ("right-cancel", False, True, "Cancel", False),
        ("right-move-conflict", False, True, "Move here", True),
    ]
    for name, shift, right_button, answer, conflict in scenarios:
        work = home.parent / f"drag-{name}"
        left = work / "left"
        right = work / "right"
        scenario_home = work / "home"
        left.mkdir(parents=True)
        right.mkdir()
        scenario_home.mkdir()
        (left / "a.txt").write_text("new", encoding="utf-8")
        into_folder = name == "right-move-into-folder"
        if into_folder:
            (right / "dest").mkdir()
        if conflict:
            (right / "a.txt").write_text("old", encoding="utf-8")
        config = (
            "# zipbox settings\n"
            f'left_folder = "{left}"\n'
            f'right_folder = "{right}"\n'
        )
        process, log = launch(binary, None, scenario_home, seven, None, config)
        try:
            if wait_frame("zipbox", process=process) is None:
                errors.append(f"drag/{name}: no main window")
                continue
            wanted = ["a.txt", "dest/"] if into_folder else ["a.txt"]
            if not wait_for_text("zipbox", wanted, process=process):
                errors.append(f"drag/{name}: the file or folder is not listed")
                continue
            time.sleep(1.0)
            # First row is "..", the next row is the second row of each
            # panel; the blank point in the right panel is below its rows.
            dest = (900, 270) if into_folder else (900, 420)
            drag(
                (300, 270),
                dest,
                shift=shift,
                button=3 if right_button else 1,
            )
            moving = shift
            if right_button:
                dialog = wait_frame("Copy or Move", 10, process=process)
                if dialog is None:
                    errors.append(f"drag/{name}: the copy/move dialog did not appear")
                    continue
                tree = tree_text(dialog)
                for button in ("Copy here", "Move here", "Cancel"):
                    if button not in tree:
                        errors.append(
                            f"drag/{name}: the dialog has no {button} button"
                        )
                buttons = find_nodes(
                    dialog,
                    lambda node, answer=answer: node.get_role_name()
                    == "push button"
                    and (node.get_name() or "") == answer,
                )
                if not buttons:
                    errors.append(f"drag/{name}: cannot press {answer}")
                    continue
                buttons[0].do_action(0)
                if answer == "Cancel":
                    time.sleep(0.5)
                    if not wait_file_text(left / "a.txt", "new"):
                        errors.append(f"drag/{name}: Cancel removed the source")
                    if (right / "a.txt").exists() or (right / "a (1).txt").exists():
                        errors.append(f"drag/{name}: Cancel wrote into the target")
                    continue
                moving = answer == "Move here"
                if conflict:
                    conflict_dialog = wait_frame(
                        "Confirm file replace", 10, process=process
                    )
                    if conflict_dialog is None:
                        errors.append(
                            f"drag/{name}: the conflict dialog did not appear"
                        )
                        continue
                    buttons = find_nodes(
                        conflict_dialog,
                        lambda node: node.get_role_name() == "push button"
                        and (node.get_name() or "") == "Rename",
                    )
                    if not buttons:
                        errors.append(f"drag/{name}: cannot press Rename")
                        continue
                    buttons[0].do_action(0)
                    if not wait_file_text(right / "a (1).txt", "new"):
                        errors.append(f"drag/{name}: the renamed copy did not appear")
                    if not wait_file_text(right / "a.txt", "old"):
                        errors.append(f"drag/{name}: the old target changed")
                    if not wait_file_missing(left / "a.txt"):
                        errors.append(f"drag/{name}: the source was not moved")
                    continue
            if conflict:
                # Shift-move onto an existing target asks Rename.
                conflict_dialog = wait_frame(
                    "Confirm file replace", 10, process=process
                )
                if conflict_dialog is None:
                    errors.append(f"drag/{name}: the conflict dialog did not appear")
                    continue
                buttons = find_nodes(
                    conflict_dialog,
                    lambda node: node.get_role_name() == "push button"
                    and (node.get_name() or "") == "Rename",
                )
                if not buttons:
                    errors.append(f"drag/{name}: cannot press Rename")
                    continue
                buttons[0].do_action(0)
                if not wait_file_text(right / "a (1).txt", "new"):
                    errors.append(f"drag/{name}: the renamed copy did not appear")
                if not wait_file_text(right / "a.txt", "old"):
                    errors.append(f"drag/{name}: the old target changed")
                if not wait_file_missing(left / "a.txt"):
                    errors.append(f"drag/{name}: the source was not moved")
            elif moving:
                moved_to = right / "dest" / "a.txt" if into_folder else right / "a.txt"
                if not wait_file_text(moved_to, "new"):
                    errors.append(f"drag/{name}: the moved file did not arrive")
                if not wait_file_missing(left / "a.txt"):
                    errors.append(f"drag/{name}: the source was not moved")
            else:
                if not wait_file_text(right / "a.txt", "new"):
                    errors.append(f"drag/{name}: the copied file did not arrive")
                if not wait_file_text(left / "a.txt", "new"):
                    errors.append(f"drag/{name}: the source disappeared on a copy")
        finally:
            stop(process, log)
    return errors


def queue_case(binary: Path, home: Path, seven: str) -> list[str]:
    """A job starts, a second waits, Cancel drops the waiting one."""
    work = home.parent / "queue"
    work.mkdir(parents=True, exist_ok=True)
    staging = work / "staging"
    staging.mkdir(exist_ok=True)
    for name in ("slow.txt", "quick.txt"):
        (staging / name).write_text(name, encoding="utf-8")
    for name in ("slow", "quick"):
        subprocess.run(
            [seven, "a", "-bso0", "-bsp0", str(home / f"{name}.7z"), f"{name}.txt"],
            cwd=staging,
            check=True,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
    for name in ("slow.txt", "quick.txt"):
        (staging / name).unlink()

    # The fake engine writes a progress line and then keeps running, so
    # the first extraction has a Cancel button for as long as the test
    # needs it.  Everything else is the real engine.
    fake_dir = work / "fake"
    fake_dir.mkdir()
    wrapper = fake_dir / "7zz"
    calls = work / "calls.log"
    wrapper.write_text(
        "#!/bin/sh\n"
        'case "$1" in\n'
        "  x|e)\n"
        '    case "$*" in\n'
        "      *slow.7z*)\n"
        f'        echo call >> "{calls}"\n'
        "        printf '  5%% 1 - slow.txt\\n'\n"
        "        sleep 600\n"
        "        exit 0\n"
        "        ;;\n"
        "    esac\n"
        "    ;;\n"
        "esac\n"
        f'exec "{seven}" "$@"\n',
        encoding="utf-8",
    )
    wrapper.chmod(0o755)

    def engine_calls() -> int:
        try:
            return calls.read_text(encoding="utf-8").count("call")
        except FileNotFoundError:
            return 0

    process, log = launch(binary, None, home, str(wrapper))
    errors = []
    try:
        main_window = wait_frame("zipbox")
        if main_window is None:
            return ["queue: no main window"]
        if not wait_for_text("zipbox", ["quick.7z", "slow.7z"]):
            return ["queue: the archives are not listed"]
        time.sleep(1.0)
        # "..", quick.7z, slow.7z: the third row is the slow archive.
        click(300, 306)
        activate(process, "extract-here")
        progress_seen = wait_frame("Working", 20)
        if progress_seen is None:
            errors.append("queue: the progress window did not appear")
        elif not wait_label("Working", "slow.txt", 5):
            errors.append("queue: the progress window does not name the running file")
        if engine_calls() != 1:
            errors.append(f"queue: expected one extraction, saw {engine_calls()}")

        activate(process, "extract-here")
        if not wait_label("zipbox", "1 task(s) waiting"):
            errors.append("queue: the second extraction was not queued")
        if not wait_label("Working", "Extract Here", 5):
            errors.append("queue: the progress window does not name the waiting task")

        progress = wait_frame("Working", 10)
        cancel = (
            find_nodes(
                progress,
                lambda node: node.get_role_name() == "push button"
                and (node.get_name() or "") == "Cancel",
            )
            if progress
            else []
        )
        if not cancel:
            errors.append("queue: the progress window has no Cancel button")
        else:
            cancel[0].do_action(0)
        if not wait_label("zipbox", "Cancelling; 1 task(s) dropped", 10):
            errors.append("queue: Cancel did not say it dropped the waiting task")

        # Give a drained queue time to start the next job.
        time.sleep(1.5)
        if engine_calls() != 1:
            errors.append("queue: the dropped task started after all")
    finally:
        stop(process, log)
    return errors


def page_row(dialog, name: str):
    """The list row of a sidebar page, found through its label."""
    for label in find_nodes(
        dialog,
        lambda node: node.get_role_name() == "label" and (node.get_name() or "") == name,
    ):
        node = label
        for _ in range(4):
            node = node.get_parent()
            if node is None:
                break
            if node.get_role_name() in (
                "list item",
                "table row",
                "tree item",
                "list box row",
            ):
                return node
    return None


def wait_files(paths: list[Path], present: bool, timeout: float = 10.0) -> bool:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if all(path.exists() == present for path in paths):
            return True
        time.sleep(0.2)
    return False


def clear_recent_case(binary: Path, home: Path, seven: str) -> list[str]:
    """Options ▸ Settings clears File ▸ Recent Archives."""
    errors = []
    work = home.parent / "clear-recent"
    left = work / "left"
    right = work / "right"
    scenario_home = work / "home"
    left.mkdir(parents=True)
    right.mkdir()
    scenario_home.mkdir()
    (left / "a.txt").write_text("new", encoding="utf-8")
    state = scenario_home.parent / f"{scenario_home.name}-state"
    recent = state / "config" / "zipbox" / "recent"
    recent.parent.mkdir(parents=True, exist_ok=True)
    recent.write_text(str(scenario_home / "old.7z") + "\n", encoding="utf-8")
    gtk_recent = scenario_home / ".local" / "share" / "recently-used.xbel"
    gtk_recent.parent.mkdir(parents=True, exist_ok=True)
    gtk_recent.write_text(
        """<?xml version="1.0" encoding="UTF-8"?>
<xbel version="1.0"
      xmlns:bookmark="http://www.freedesktop.org/standards/desktop-bookmarks"
      xmlns:mime="http://www.freedesktop.org/standards/shared-mime-info">
  <bookmark href="file:///tmp/old.7z" added="2026-12-19T02:07:48.129217Z" modified="2026-12-19T02:07:48.129223Z" visited="2026-12-19T02:07:48.129218Z">
    <info>
      <metadata owner="http://freedesktop.org">
        <mime:mime-type type="application/x-7z-compressed"/>
        <bookmark:applications>
          <bookmark:application name="zipbox" exec="&apos;zipbox %u&apos;" modified="2026-12-19T02:07:48.129220Z" count="1"/>
        </bookmark:applications>
      </metadata>
    </info>
  </bookmark>
</xbel>
""",
        encoding="utf-8",
    )
    config = (
        "# zipbox settings\n"
        f'left_folder = "{left}"\n'
        f'right_folder = "{right}"\n'
    )
    process, log = launch(binary, None, scenario_home, seven, None, config)
    try:
        if wait_frame("zipbox", process=process) is None:
            return ["clear-recent: no main window"]
        time.sleep(0.5)
        activate(process, "options")
        dialog = wait_frame("Options", 20, process=process)
        if dialog is None:
            return ["clear-recent: Options did not open"]
        row = page_row(dialog, "Settings")
        if row is None:
            return ["clear-recent: the sidebar has no Settings page"]
        selection = row.get_parent().get_selection_iface()
        if selection is None:
            return ["clear-recent: the sidebar cannot be selected"]
        selection.select_child(row.get_index_in_parent())
        if not wait_label(
            "Options",
            "Clears File > Recent Archives and the recent files shown in the Open dialog.",
            10,
        ):
            errors.append("clear-recent: the Settings page has no recent archives note")
        buttons = find_nodes(
            dialog,
            lambda node: node.get_role_name() == "push button"
            and (node.get_name() or "") == "Clear Recent Archives",
        )
        if not buttons:
            errors.append("clear-recent: no Clear Recent Archives button")
        else:
            buttons[0].do_action(0)
            if not wait_file_text(recent, "", 10):
                errors.append("clear-recent: the recent archives file was not cleared")
            if not wait_file_without(gtk_recent, "old.7z", 10):
                errors.append("clear-recent: the file dialog recent list was not cleared")
            if not wait_label("zipbox", "Recent archives cleared", 10):
                errors.append("clear-recent: the status does not say the list was cleared")
    finally:
        stop(process, log)
    return errors


def file_manager_case(binary: Path, home: Path, seven: str) -> list[str]:
    """Options ▸ File manager installs and removes the user copy."""
    # An empty system folder hides the copy the .deb put into /usr/share
    # on the machine running this test.
    system_data = home.parent / "file-manager-system-data"
    system_data.mkdir(exist_ok=True)
    process, log = launch(
        binary, None, home, seven, {"ZIPBOX_SYSTEM_DATA": str(system_data)}
    )
    errors = []
    try:
        if wait_frame("zipbox") is None:
            return ["file manager: no main window"]
        time.sleep(1.0)
        activate(process, "options")
        dialog = wait_frame("Options", 20)
        if dialog is None:
            return ["file manager: Options did not open"]

        row = page_row(dialog, "File manager")
        if row is None:
            errors.append("file manager: the sidebar has no File manager page")
            return errors
        # The sidebar is a GtkListBox; its Selection interface is what
        # selects a page (GTK4 reports no screen rectangles for rows on
        # a bare Xvfb, so a synthetic click has nowhere to land).
        selection = row.get_parent().get_selection_iface()
        if selection is None:
            errors.append("file manager: the sidebar cannot be selected")
            return errors
        selection.select_child(row.get_index_in_parent())
        if not wait_label("Options", "GNOME Files (Nautilus)", 10):
            errors.append("file manager: the page lists no Nautilus entry")
            return errors
        if not wait_label("Options", "Not installed", 10):
            errors.append("file manager: a fresh home does not say Not installed")

        data = home / ".local" / "share"
        python = data / "nautilus-python" / "extensions" / "zipbox.py"
        menu = data / "kio" / "servicemenus"
        desktops = [menu / "zipbox-archives.desktop", menu / "zipbox-files.desktop"]

        install = find_nodes(
            dialog,
            lambda node: node.get_role_name() == "push button"
            and (node.get_name() or "") == "Install for this user",
        )
        if not install:
            errors.append("file manager: no Install for this user button")
            return errors
        install[0].do_action(0)
        if not wait_files([python, *desktops], True):
            errors.append("file manager: Install for this user wrote no files")
        else:
            text = python.read_text(encoding="utf-8")
            if str(binary) not in text:
                errors.append("file manager: the extension does not start this binary")
            desktop = desktops[0].read_text(encoding="utf-8")
            if f"Exec={binary} --menu" not in desktop:
                errors.append("file manager: the Dolphin menu does not start this binary")
        if not wait_label("Options", "Installed for this user", 10):
            errors.append("file manager: the page does not show the user copy")

        remove = find_nodes(
            dialog,
            lambda node: node.get_role_name() == "push button"
            and (node.get_name() or "") == "Remove the user copy",
        )
        if not remove:
            errors.append("file manager: no Remove the user copy button")
        else:
            remove[0].do_action(0)
            if not wait_files([python, *desktops], False):
                errors.append("file manager: Remove the user copy left files behind")
            if not wait_label("Options", "Not installed", 10):
                errors.append("file manager: the page still shows the copy")
    finally:
        stop(process, log)
    return errors


def feedback_case(binary: Path, home: Path, seven: str) -> list[str]:
    """Help ▸ Send Feedback shows the report and copies it."""
    process, log = launch(binary, None, home, seven)
    errors = []
    try:
        if wait_frame("zipbox") is None:
            return ["feedback: no main window"]
        time.sleep(1.0)
        activate(process, "feedback")
        dialog = wait_frame("Send Feedback", 20)
        if dialog is None:
            return ["feedback: Send Feedback did not open"]
        labels_text = "\n".join(labels(dialog))
        for needle in [
            "Report a problem or suggest an improvement.",
            "Include this information when reporting an issue:",
        ]:
            if needle not in labels_text:
                errors.append(f"feedback: missing text {needle!r}")
        copy = find_nodes(
            dialog,
            lambda node: node.get_role_name() == "push button"
            and (node.get_name() or "") == "Copy Report",
        )
        if not copy:
            errors.append("feedback: no Copy Report button")
        else:
            copy[0].do_action(0)
            if not wait_label(
                "Send Feedback",
                "The report was copied to the clipboard.",
                10,
            ):
                errors.append("feedback: copying the report gave no confirmation")
        for name in ("Gitee Issues", "GitHub Issues"):
            if not find_nodes(
                dialog,
                lambda node, name=name: node.get_role_name() == "push button"
                and (node.get_name() or "") == name,
            ):
                errors.append(f"feedback: no {name} button")
    finally:
        stop(process, log)
    return errors


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument(
        "--binary",
        default=str(ROOT / "target" / "release" / "zipbox"),
    )
    parser.add_argument("--timeout", type=float, default=30.0)
    args = parser.parse_args()

    binary = Path(args.binary).resolve()
    if not binary.is_file():
        print(f"interactions: {binary} is missing", file=sys.stderr)
        return 2
    seven = seven_zip()
    if not seven:
        print("interactions: 7zz or 7z is required", file=sys.stderr)
        return 2

    start_keyring()
    base = Path(tempfile.mkdtemp(prefix="zipbox-interactions-"))
    errors = []
    try:
        # A fresh HOME per scenario keeps the settings out of the way.
        for name, run in [
            ("password", password_case),
            ("volume", volume_case),
            ("hierarchy", hierarchy_case),
            ("restore-archive", restore_archive_case),
            ("hidden-toggle", hidden_toggle_case),
            ("right-click", right_click_case),
            ("selection", selection_case),
            ("clipboard-context", clipboard_context_case),
            ("cut", cut_case),
            ("queue", queue_case),
            ("conflict", lambda b, h, s: conflict_case(b, h.parent, s)),
            ("drag", drag_case),
            ("clear-recent", clear_recent_case),
            ("file-manager", file_manager_case),
            ("feedback", feedback_case),
        ]:
            home = base / f"{name}-home"
            home.mkdir()
            try:
                case_errors = run(binary, home, seven)
            except Exception as error:  # noqa: BLE001
                traceback.print_exc()
                case_errors = [f"{name}: unexpected failure: {error}"]
            if case_errors:
                log = base / f"{home.name}-app.log"
                if log.is_file():
                    print(f"--- {name} application log ---", file=sys.stderr)
                    print(log.read_text(errors="replace")[-4000:], file=sys.stderr)
            errors.extend(case_errors)
    finally:
        shutil.rmtree(base, ignore_errors=True)

    if errors:
        print("\nFAIL", file=sys.stderr)
        for error in errors:
            print(f"  - {error}", file=sys.stderr)
        return 1
    print(
        "PASS: password, missing-volume, hierarchy, restore archive, "
        "hidden toggle, right click, selection, folder-row paste, "
        "archive cut, task queue, local conflicts, drag copy/move "
        "(Shift and right button), clear recent archives, file manager "
        "menus and feedback"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
