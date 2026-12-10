#!/usr/bin/env python3
"""Interaction tests for the password and missing-volume dialogs.

`smoke.py` checks that the window and a listing appear.  These scenarios
need a click and a second window, so they get their own script: an
encrypted archive inside another archive must ask for the inner
password, and a split set with a missing volume must offer the manual
first-volume chooser.
"""

from __future__ import annotations

import argparse
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

try:
    import gi

    gi.require_version("Atspi", "2.0")
    from gi.repository import Atspi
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


def wait_frame(title_contains: str, timeout: float = 20.0):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        for frame in frames():
            if title_contains in (frame.get_name() or ""):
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


def launch(binary: Path, archive: Path, home: Path, seven: str | None):
    env = os.environ.copy()
    env.update(
        {
            "HOME": str(home),
            "XDG_CONFIG_HOME": str(home / "config"),
            "XDG_CACHE_HOME": str(home / "cache"),
            "ZS_LANG": "en",
        }
    )
    if seven:
        env["SEVENZIP_GUI_BINARY"] = seven
    log = (home / "app.log").open("w", encoding="utf-8")
    process = subprocess.Popen(
        [str(binary), str(archive)],
        env=env,
        cwd=str(ROOT),
        stdout=log,
        stderr=subprocess.STDOUT,
    )
    return process, log


def stop(process, log) -> None:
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
        for name, run in [("password", password_case), ("volume", volume_case)]:
            home = base / f"{name}-home"
            home.mkdir()
            errors.extend(run(binary, home, seven))
    finally:
        shutil.rmtree(base, ignore_errors=True)

    if errors:
        print("\nFAIL", file=sys.stderr)
        for error in errors:
            print(f"  - {error}", file=sys.stderr)
        return 1
    print("PASS: password dialog and missing-volume dialog")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
