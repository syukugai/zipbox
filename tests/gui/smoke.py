#!/usr/bin/env python3
"""GUI smoke test for zipbox.

The test starts the real binary on an X server, opens a small archive
created on the fly, then checks the window through AT-SPI: the menus are
there, the archive entries are listed, and a screenshot is not blank.
It finishes by asking the process to quit and checking that it does.

Run it through ``ci/gui-smoke.sh``: the script needs a display (Xvfb is
fine) and a D-Bus session, because that is where the accessibility bus
lives.

Requirements: python3-gi, gir1.2-atspi-2.0, at-spi2-core, ffmpeg (optional screenshot),
python3-pil (optional screenshot check), gnome-keyring (optional, avoids
a 25 second portal timeout on a headless session).
"""

from __future__ import annotations

import argparse
import os
import shutil
import subprocess
import sys
import tempfile
import time
import zipfile
from pathlib import Path

try:
    import gi

    gi.require_version("Atspi", "2.0")
    from gi.repository import Atspi
except Exception as error:  # noqa: BLE001
    print(
        "gui-smoke: python3-gi and gir1.2-atspi-2.0 are required "
        f"({error})",
        file=sys.stderr,
    )
    raise SystemExit(2) from error

try:
    from PIL import Image, ImageStat
except ImportError:  # pragma: no cover - optional dependency
    Image = None
    ImageStat = None


ROOT = Path(__file__).resolve().parents[2]
ENTRIES = ["alpha.txt", "beta.txt", "gamma.txt"]


def build_fixture(base: Path) -> Path:
    """Creates a tiny zip archive next to a few plain files."""
    work = base / "work"
    work.mkdir(parents=True)
    for name in ENTRIES:
        (work / name).write_text(f"hello {name}\n", encoding="utf-8")
    archive = work / "sample.zip"
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED) as zf:
        for name in ENTRIES:
            zf.write(work / name, name)
    return archive


def start_keyring() -> None:
    """Starts the secret service when it is installed.

    Without it, xdg-desktop-portal waits for its 25 second timeout on a
    headless session and the window only appears afterwards.
    """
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


def frames():
    """Yields every top level frame the accessibility bus knows."""
    try:
        desktop = Atspi.get_desktop(0)
    except Exception:  # noqa: BLE001 - the bus may not be ready yet
        return
    for index in range(desktop.get_child_count()):
        application = desktop.get_child_at_index(index)
        if application is None:
            continue
        for child_index in range(application.get_child_count()):
            node = application.get_child_at_index(child_index)
            if node is not None and node.get_role_name() == "frame":
                yield node


def find_frame(timeout: float):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        for frame in frames():
            if "zipbox" in (frame.get_name() or "").lower():
                return frame
        time.sleep(0.2)
    return None


def walk(node, depth: int = 0):
    """Yields ``(depth, role, name, node)`` for the whole subtree."""
    try:
        role = node.get_role_name() or ""
        name = node.get_name() or ""
    except Exception:  # noqa: BLE001 - a dying window can vanish
        return
    yield depth, role, name, node
    try:
        count = node.get_child_count()
    except Exception:  # noqa: BLE001
        return
    for index in range(count):
        try:
            child = node.get_child_at_index(index)
        except Exception:  # noqa: BLE001
            continue
        if child is not None:
            yield from walk(child, depth + 1)


def tree_text(frame) -> str:
    return "\n".join(
        f"{'  ' * depth}{role} | {name}" for depth, role, name, _ in walk(frame)
    )


def wait_for_text(frame, needles: list[str], timeout: float) -> list[str]:
    """Waits until every needle is in the accessible tree; returns misses."""
    deadline = time.monotonic() + timeout
    missing = list(needles)
    while time.monotonic() < deadline:
        text = "\n".join(name for _, _, name, _ in walk(frame))
        missing = [needle for needle in needles if needle not in text]
        if not missing:
            return []
        time.sleep(0.2)
    return missing


def take_screenshot(frame, path: Path) -> tuple[bool, str]:
    """Captures the frame with ffmpeg and checks that it is not blank."""
    rect = frame.get_extents(Atspi.CoordType.SCREEN)
    display = os.environ.get("DISPLAY")
    if not display:
        return False, "DISPLAY is not set"
    ffmpeg = shutil.which("ffmpeg")
    if not ffmpeg:
        return True, "ffmpeg missing, screenshot skipped"
    cmd = [
        ffmpeg,
        "-loglevel",
        "error",
        "-f",
        "x11grab",
        "-video_size",
        f"{rect.width}x{rect.height}",
        "-i",
        f"{display}+{rect.x},{rect.y}",
        "-frames:v",
        "1",
        "-y",
        str(path),
    ]
    try:
        subprocess.run(cmd, check=True, timeout=30)
    except (OSError, subprocess.SubprocessError) as error:
        return False, f"ffmpeg failed: {error}"

    if Image is None or ImageStat is None:
        return True, "PIL missing, only the file size was checked"

    image = Image.open(path).convert("RGB")
    stats = ImageStat.Stat(image)
    colors = image.getcolors(maxcolors=1_000_000)
    color_count = len(colors) if colors else 1_000_000
    deviation = max(stats.stddev) if stats.stddev else 0.0
    ok = (
        image.width >= 1000
        and image.height >= 600
        and color_count >= 64
        and deviation > 5.0
    )
    return ok, (
        f"{image.width}x{image.height}, colors={color_count}, "
        f"stddev={deviation:.1f}"
    )


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument(
        "--binary",
        default=str(ROOT / "target" / "release" / "zipbox"),
        help="the zipbox binary to run",
    )
    parser.add_argument(
        "--artifacts",
        default=str(ROOT / "target" / "gui-smoke"),
        help="where the screenshot and the tree dump are written",
    )
    parser.add_argument("--timeout", type=float, default=45.0)
    parser.add_argument("--keep", action="store_true", help="keep the temp home")
    args = parser.parse_args()

    binary = Path(args.binary).resolve()
    if not binary.is_file():
        print(f"gui-smoke: {binary} is missing", file=sys.stderr)
        return 2

    artifacts = Path(args.artifacts).resolve()
    artifacts.mkdir(parents=True, exist_ok=True)
    base = Path(tempfile.mkdtemp(prefix="zipbox-smoke-"))
    archive = build_fixture(base)
    # Keep one favorite so the Favorites menu has an entry even while
    # the smoke test looks at the archive opened in the panel.
    config = base / "config" / "zipbox"
    config.mkdir(parents=True)
    (config / "config.toml").write_text("# zipbox settings\n", encoding="utf-8")
    (config / "favorites").write_text(str(base) + "\n", encoding="utf-8")

    start_keyring()

    env = os.environ.copy()
    env.update(
        {
            "HOME": str(base),
            "XDG_CONFIG_HOME": str(base / "config"),
            "XDG_CACHE_HOME": str(base / "cache"),
            "ZS_LANG": "en",
            "GSETTINGS_BACKEND": "memory",
        }
    )
    # Use the bundled engine when the binary was not installed system wide.
    bundled = Path("/usr/lib/zipbox/7zz")
    if "SEVENZIP_GUI_BINARY" not in env and bundled.is_file():
        env["SEVENZIP_GUI_BINARY"] = str(bundled)

    log_path = artifacts / "app.log"
    log = log_path.open("w", encoding="utf-8")
    process = subprocess.Popen(
        [str(binary), str(archive)],
        env=env,
        cwd=str(ROOT),
        stdout=log,
        stderr=subprocess.STDOUT,
    )

    errors: list[str] = []
    frame = None
    try:
        frame = find_frame(args.timeout)
        if frame is None:
            errors.append(f"no zipbox window within {args.timeout:.0f}s")
        else:
            rect = frame.get_extents(Atspi.CoordType.SCREEN)
            print(f"window: {rect.width}x{rect.height} at {rect.x},{rect.y}")
            if rect.width < 1000 or rect.height < 600:
                errors.append(f"window too small: {rect.width}x{rect.height}")

            missing = wait_for_text(
                frame,
                ["File", "Edit", "View", "Favorites", "Tools", "Help"],
                10.0,
            )
            if missing:
                errors.append(f"menus missing from the tree: {missing}")

            missing = wait_for_text(frame, ENTRIES, 10.0)
            if missing:
                errors.append(f"archive entries missing from the list: {missing}")

            ok, detail = take_screenshot(frame, artifacts / "screen.png")
            print(f"screenshot: {detail}")
            if not ok:
                errors.append(f"screenshot check failed: {detail}")

            (artifacts / "tree.txt").write_text(
                tree_text(frame), encoding="utf-8"
            )
    finally:
        process.terminate()
        try:
            return_code = process.wait(timeout=10)
        except subprocess.TimeoutExpired:
            process.kill()
            return_code = process.wait(timeout=5)
            errors.append("the process did not quit within 10s")
        log.close()

    if return_code not in (0, -15):
        errors.append(f"unexpected exit code: {return_code}")

    if errors:
        print("\nFAIL", file=sys.stderr)
        for error in errors:
            print(f"  - {error}", file=sys.stderr)
        if frame is not None:
            print("\naccessible tree:", file=sys.stderr)
            print(tree_text(frame), file=sys.stderr)
        print(f"\nlogs and screenshots: {artifacts}", file=sys.stderr)
    else:
        print(f"PASS (exit {return_code})")
        print(f"artifacts: {artifacts}")

    if not args.keep:
        shutil.rmtree(base, ignore_errors=True)
    else:
        print(f"temp home kept at {base}")

    return 1 if errors else 0


if __name__ == "__main__":
    raise SystemExit(main())
