#!/usr/bin/env python3
"""Capture the bilingual screenshots for the in-app help.

The script runs the release binary on an isolated Xvfb display and
session bus with a temporary HOME / XDG configuration and a synthetic
demo folder.  It only captures the zipbox window, never the desktop or
other programs, and strips image metadata before writing the PNG files.

Run it from the repository root under Xvfb and dbus-run-session:

    xvfb-run -a -s "-screen 0 1280x800x24" dbus-run-session -- \
        /usr/bin/python3 tests/gui/help_screenshots.py
"""

from __future__ import annotations

import argparse
import os
import shutil
import subprocess
import sys
import tempfile
import time
from datetime import datetime, timezone
from pathlib import Path

try:
    from PIL import Image
except ImportError as error:  # pragma: no cover
    print(f"help-screenshots: Pillow is required ({error})", file=sys.stderr)
    raise SystemExit(2) from error

sys.path.insert(0, str(Path(__file__).resolve().parent))
import interactions as gui  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
DEMO = Path(tempfile.gettempdir()) / "zipbox-help-demo"
FIXED_TIME = datetime(2026, 1, 15, 9, 30, tzinfo=timezone.utc).timestamp()


def seven_zip() -> str:
    for candidate in ("/usr/lib/zipbox/7zz", shutil.which("7zz"), shutil.which("7z")):
        if candidate and Path(candidate).is_file():
            return candidate
    raise RuntimeError("7zz or 7z is required")


def touch_fixed(path: Path) -> None:
    os.utime(path, (FIXED_TIME, FIXED_TIME))


def build_fixture() -> tuple[Path, Path, Path, Path]:
    """Create neutral demo files and one archive at the fixed demo path."""
    if DEMO.exists():
        shutil.rmtree(DEMO)
    left = DEMO / "demo"
    right = DEMO / "output"
    drag_left = DEMO / "drag-source"
    drag_right = DEMO / "drag-target"
    for folder in (left, right, drag_left, drag_right):
        folder.mkdir(parents=True)

    (left / "Documents").mkdir()
    (left / "Documents" / "guide.txt").write_text(
        "Getting started with the demo folder.\n", encoding="utf-8"
    )
    (left / "Documents" / "list.txt").write_text(
        "One\nTwo\nThree\n", encoding="utf-8"
    )
    (left / "Photos").mkdir()
    (left / "notes.txt").write_text(
        "This is a synthetic note for the help screenshots.\n", encoding="utf-8"
    )
    (left / "todo.md").write_text(
        "# Demo tasks\n\n- Open an archive\n- Copy a file\n", encoding="utf-8"
    )

    (right / "Documents").mkdir()
    (right / "Documents" / "guide.txt").write_text(
        "Getting started with the demo folder.\n", encoding="utf-8"
    )
    (right / "notes.txt").write_text(
        "Copy of the synthetic note.\n", encoding="utf-8"
    )
    (right / "plan.md").write_text(
        "# Plan\n\nA neutral synthetic document.\n", encoding="utf-8"
    )

    (drag_left / "notes.txt").write_text(
        "Synthetic drag source note.\n", encoding="utf-8"
    )

    staging = DEMO / "staging"
    (staging / "docs").mkdir(parents=True)
    (staging / "docs" / "guide.txt").write_text(
        "Archive guide entry.\n", encoding="utf-8"
    )
    (staging / "docs" / "readme.txt").write_text(
        "Archive readme entry.\n", encoding="utf-8"
    )
    (staging / "notes.txt").write_text(
        "Archive notes entry.\n", encoding="utf-8"
    )
    (staging / "todo.md").write_text(
        "Archive todo entry.\n", encoding="utf-8"
    )
    # Fixed timestamps before packing make the archive entries synthetic too.
    for path in sorted(DEMO.rglob("*"), reverse=True):
        touch_fixed(path)
    seven = seven_zip()
    archive = left / "sample.7z"
    subprocess.run(
        [seven, "a", "-bso0", "-bsp0", str(archive), "docs", "notes.txt", "todo.md"],
        cwd=staging,
        check=True,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    touch_fixed(archive)
    return left, right, drag_left, drag_right


def isolated_env(language: str, seven: str, token: str) -> dict[str, str]:
    """A minimal environment with no reference to the real user's config."""
    state = DEMO / f"isolation-{token}"
    (state / "home").mkdir(parents=True, exist_ok=True)
    for part in ("config", "cache", "data"):
        (state / part).mkdir(exist_ok=True)
    env = {
        "PATH": "/usr/bin:/bin",
        "LANG": "C.UTF-8",
        "LC_ALL": "C.UTF-8",
        "TZ": "UTC",
        "HOME": str(state / "home"),
        "XDG_CONFIG_HOME": str(state / "config"),
        "XDG_CACHE_HOME": str(state / "cache"),
        "XDG_DATA_HOME": str(state / "data"),
        "DISPLAY": os.environ["DISPLAY"],
        "DBUS_SESSION_BUS_ADDRESS": os.environ["DBUS_SESSION_BUS_ADDRESS"],
        "XDG_RUNTIME_DIR": os.environ.get("XDG_RUNTIME_DIR", ""),
        "XAUTHORITY": os.environ.get("XAUTHORITY", ""),
        "ZS_LANG": language,
        "SEVENZIP_GUI_BINARY": seven,
        "GSETTINGS_BACKEND": "memory",
    }
    for key in ("DISPLAY", "HOME", "XDG_CONFIG_HOME", "XDG_CACHE_HOME", "XDG_DATA_HOME"):
        if key == "DISPLAY":
            continue
        value = env[key]
        if not value.startswith(str(DEMO)):
            raise RuntimeError(f"{key} is not isolated: {value}")
    return env


def write_config(
    env: dict[str, str],
    language: str,
    left: Path,
    right: Path,
) -> None:
    config_dir = Path(env["XDG_CONFIG_HOME"]) / "zipbox"
    config_dir.mkdir(parents=True, exist_ok=True)
    (config_dir / "config.toml").write_text(
        "# zipbox settings\n"
        f'left_folder = "{left}"\n'
        f'right_folder = "{right}"\n'
        'active = "0"\n'
        'two_panels = "true"\n'
        'view_mode_left = "3"\n'
        'view_mode_right = "3"\n'
        'show_path_bar = "true"\n'
        'show_hidden = "false"\n'
        'show_parent = "true"\n'
        'auto_refresh = "false"\n'
        'flat = "false"\n'
        'check_updates = "false"\n'
        f'language = "{language}"\n',
        encoding="utf-8",
    )
    # Keep GTK's own recent list empty too.
    data_dir = Path(env["XDG_DATA_HOME"])
    data_dir.mkdir(parents=True, exist_ok=True)
    for name in ("recently-used.xbel",):
        target = data_dir / name
        if target.exists():
            target.unlink()


def launch(
    binary: Path,
    env: dict[str, str],
    archive: Path | None = None,
):
    log_path = Path(env["HOME"]).parent / "app.log"
    log = log_path.open("w", encoding="utf-8")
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


def capture(frame, path: Path, temp_dir: Path) -> None:
    rect = frame.get_extents(gui.Atspi.CoordType.SCREEN)
    raw = temp_dir / ("raw-" + path.name)
    display = os.environ["DISPLAY"]
    subprocess.run(
        [
            "ffmpeg",
            "-loglevel",
            "error",
            "-f",
            "x11grab",
            "-video_size",
            f"{rect.width}x{rect.height}",
            "-draw_mouse",
            "0",
            "-i",
            f"{display}+{rect.x},{rect.y}",
            "-frames:v",
            "1",
            "-y",
            str(raw),
        ],
        check=True,
        timeout=30,
    )
    with Image.open(raw) as image:
        # Converting to RGB drops any ancillary metadata chunks.
        image.convert("RGB").save(path, format="PNG", optimize=True)
    raw.unlink(missing_ok=True)


def main_window_frame(process):
    frame = gui.wait_frame("zipbox", 20, process=process)
    if frame is None:
        raise RuntimeError("main window did not appear")
    return frame


def wait_text(process, text: str) -> None:
    if not gui.wait_for_text("zipbox", [text], 20, process=process):
        raise RuntimeError(f"main window did not list {text!r}")
    time.sleep(1.0)


def shoot_main(
    binary: Path,
    seven: str,
    language: str,
    left: Path,
    right: Path,
    output: Path,
) -> None:
    token = f"main-{language}"
    env = isolated_env(language, seven, token)
    write_config(env, language, left, right)
    process, log = launch(binary, env)
    try:
        frame = main_window_frame(process)
        wait_text(process, "notes.txt")
        capture(frame, output, DEMO)
    finally:
        stop(process, log)


def shoot_archive(
    binary: Path,
    seven: str,
    language: str,
    archive: Path,
    right: Path,
    output: Path,
) -> None:
    token = f"archive-{language}"
    env = isolated_env(language, seven, token)
    write_config(env, language, archive.parent, right)
    process, log = launch(binary, env, archive)
    try:
        frame = main_window_frame(process)
        wait_text(process, "docs/")
        capture(frame, output, DEMO)
    finally:
        stop(process, log)


def shoot_drag(
    binary: Path,
    seven: str,
    language: str,
    left: Path,
    right: Path,
    output: Path,
) -> None:
    token = f"drag-{language}"
    env = isolated_env(language, seven, token)
    write_config(env, language, left, right)
    process, log = launch(binary, env)
    try:
        frame = main_window_frame(process)
        wait_text(process, "notes.txt")
        gui.drag((300, 270), (900, 420), button=3)
        title = "Copy or Move" if language == "en" else "复制或移动"
        dialog = gui.wait_frame(title, 10, process=process)
        if dialog is None:
            raise RuntimeError(f"right-drag dialog ({title}) did not appear")
        time.sleep(0.4)
        capture(dialog, output, DEMO)
    finally:
        stop(process, log)


def shoot_conflict(
    binary: Path,
    seven: str,
    language: str,
    output: Path,
) -> None:
    left = DEMO / "conflict-left"
    right = DEMO / "conflict-right"
    for path in (left, right):
        path.mkdir(parents=True, exist_ok=True)
    (left / "notes.txt").write_text("New synthetic note.\n", encoding="utf-8")
    (right / "notes.txt").write_text("Old synthetic note.\n", encoding="utf-8")
    touch_fixed(left / "notes.txt")
    touch_fixed(right / "notes.txt")
    token = f"conflict-{language}"
    env = isolated_env(language, seven, token)
    write_config(env, language, left, right)
    process, log = launch(binary, env)
    try:
        frame = main_window_frame(process)
        wait_text(process, "notes.txt")
        gui.click(300, 270)
        gui.activate(process, "clip-copy")
        gui.click(900, 270)
        gui.activate(process, "clip-paste")
        title = "Confirm file replace" if language == "en" else "确认替换文件"
        dialog = gui.wait_frame(title, 10, process=process)
        if dialog is None:
            raise RuntimeError(f"conflict dialog ({title}) did not appear")
        time.sleep(0.4)
        capture(dialog, output, DEMO)
    finally:
        stop(process, log)


def shoot_options(
    binary: Path,
    seven: str,
    language: str,
    left: Path,
    right: Path,
    output: Path,
) -> None:
    token = f"options-{language}"
    env = isolated_env(language, seven, token)
    write_config(env, language, left, right)
    process, log = launch(binary, env)
    try:
        frame = main_window_frame(process)
        wait_text(process, "notes.txt")
        gui.activate(process, "options")
        title = "Options..." if language == "en" else "选项..."
        dialog = gui.wait_frame(title, 20, process=process)
        if dialog is None:
            raise RuntimeError(f"Options dialog ({title}) did not appear")
        page_name = "Settings" if language == "en" else "设置"
        row = gui.page_row(dialog, page_name)
        if row is None:
            raise RuntimeError(f"Options page {page_name!r} not found")
        selection = row.get_parent().get_selection_iface()
        if selection is None:
            raise RuntimeError("Options sidebar cannot be selected")
        selection.select_child(row.get_index_in_parent())
        time.sleep(0.6)
        capture(dialog, output, DEMO)
    finally:
        stop(process, log)


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument(
        "--binary",
        default=str(ROOT / "target" / "release" / "zipbox"),
        help="the zipbox binary to run",
    )
    parser.add_argument(
        "--output",
        default=str(ROOT / "crates" / "zs-gui" / "assets" / "help"),
        help="directory for the PNG files",
    )
    args = parser.parse_args()

    binary = Path(args.binary).resolve()
    if not binary.is_file():
        print(f"help-screenshots: {binary} is missing", file=sys.stderr)
        return 2
    if not os.environ.get("DISPLAY") or not os.environ.get("DBUS_SESSION_BUS_ADDRESS"):
        print(
            "help-screenshots: run under xvfb-run and dbus-run-session",
            file=sys.stderr,
        )
        return 2

    seven = seven_zip()
    left, right, drag_left, drag_right = build_fixture()
    output = Path(args.output)
    output.mkdir(parents=True, exist_ok=True)
    archive = left / "sample.7z"

    for language, suffix in (("en", "en"), ("zh_CN", "zh_cn")):
        shoot_main(binary, seven, language, left, right, output / f"main-{suffix}.png")
        shoot_archive(
            binary, seven, language, archive, right, output / f"archive-{suffix}.png"
        )
        shoot_drag(
            binary,
            seven,
            language,
            drag_left,
            drag_right,
            output / f"drag-{suffix}.png",
        )
        shoot_conflict(binary, seven, language, output / f"conflict-{suffix}.png")
        shoot_options(
            binary, seven, language, left, right, output / f"options-{suffix}.png"
        )
        print(f"captured {language} help screenshots", flush=True)

    shutil.rmtree(DEMO, ignore_errors=True)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
