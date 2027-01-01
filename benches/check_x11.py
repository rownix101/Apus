"""Compare real Apus XWayland frames against Vulkan-only presentation."""
import argparse
import os
from pathlib import Path
import re
import secrets
import select
import subprocess
import sys
import tempfile
import time
import traceback
import tty
import zlib

from Xlib import X, XK, display, protocol
from image_latency import find_window
from pty_throughput import barrier, image_cases, write


def capture(folder):
    tty.setraw(0)
    title = "apus-pixel-test-" + secrets.token_hex(10)
    write(f"\033]2;{title}\007\033[?25l\033[2J".encode())
    conn = display.Display()
    window = find_window(conn, title)
    time.sleep(0.3)
    if os.get_terminal_size() != (100, 30):
        raise RuntimeError("Expected the default 100x30 grid")
    transfers = image_cases()

    def frame(name, output=b"", settle=0.07):
        write(output)
        barrier()
        time.sleep(settle)
        # Exclude the unique, per-process window title.
        pixels = window.get_image(10, 32, 1000, 660, X.ZPixmap, 0xffffffff).data
        if len(pixels) != 1000 * 660 * 4:
            raise RuntimeError("Expected a 32-bit window")
        (folder / name).write_bytes(zlib.compress(pixels, 1))

    def key(symbol, expected):
        code = conn.keysym_to_keycode(symbol)
        for event in (protocol.event.KeyPress, protocol.event.KeyRelease):
            window.send_event(event(
                time=int(time.monotonic() * 1000) & 0xffffffff, root=conn.screen().root,
                window=window, child=X.NONE, root_x=0, root_y=0, event_x=0, event_y=0,
                state=0, detail=code, same_screen=1))
        conn.flush()
        if not select.select([0], [], [], 2)[0] or os.read(0, 1) != expected:
            raise RuntimeError("Unexpected input in test window")

    def resize(columns, rows):
        window.configure(width=20 + 10 * columns, height=42 + 22 * rows)
        conn.sync()
        for _ in range(50):
            if os.get_terminal_size() == (columns, rows):
                time.sleep(0.12)
                return
            time.sleep(0.02)
        raise RuntimeError("Window manager did not apply the test resize")

    frame("fill", b"\033[48;2;11;77;139m\033[2J")
    frame("prompt", b"\033[38;2;245;176;62m\033[2;5H> \033[?25h")
    for i, ch in enumerate(b"hello world"):
        key(ch, bytes([ch]))
        frame(f"typed-{i}", bytes([ch]))
    for i in range(3):
        key(XK.XK_BackSpace, b"\x7f")
        frame(f"erased-{i}", b"\b \b")
    resize(105, 31)
    frame("resized", b"\033[?25l")
    resize(100, 30)
    frame("restored", b"\033[?25h", 0.2)
    window.clear_area(10, 32, 300, 160, exposures=True)
    conn.sync()
    frame("exposed", b"!", 0.2)
    frame("styled", "\033[1;4;9mApus 中文⚡\033[0m".encode(), 0.2)
    frame("hide", b"\033[?25l")
    frame("ring", b"\033[30;1H\r\n" * 3 + b"\033[Hring")
    frame("copy", b"\033[6;7Hring")
    frame("reset", b"\033[H\033[2J")
    move = b"\033_Ga=p,i=1,p=1,C=1,q=2,c=48,r=12\033\\"
    for kind in ("rgb", "rgba"):
        frame(f"{kind}-first", b"\033[1;1H" + transfers[kind])
        for i, pos in enumerate((b"1;2", b"4;22", b"19;53", b"2;50", b"3;3")):
            frame(f"{kind}-move-{i}", b"\033[" + pos + b"H" + move)
        frame(f"{kind}-beside", b"\033[20;1Hcopy")
        frame(f"{kind}-repeat", b"\033[21;1Hcopy")
        frame(f"{kind}-erase", b"\033[20;1H\033[J")
        # Move the cursor through the image and restore the underlying grid.
        frame(f"{kind}-with-caret", b"\033[?25h\033[1;1H" + move, 0.2)
        frame(f"{kind}-carry", b"\033[1;15H" + move, 0.2)
        frame(f"{kind}-hide", b"\033[?25l")
        frame(f"{kind}-crop", b"\033[6;6H" + move[:-2] + b",x=5,y=17,w=33,h=30,X=4,Y=2\033\\")
        frame(f"{kind}-crop-move", b"\033[7;11H" + move[:-2] + b",x=5,y=17,w=33,h=30,X=4,Y=2\033\\")
        frame(f"{kind}-changed", b"\033[7;7Htext\033[6;7H" + move)
        frame(f"{kind}-reveal", b"\033[1;53H" + move)
        frame(f"{kind}-overlap", b"\033[1;29H" + move.replace(b"p=1", b"p=2"))
        frame(f"{kind}-clip", b"\033[25;95H" + move)
        frame(f"{kind}-deleted", b"\033_Ga=d,d=A,q=2\033\\")
        frame(f"{kind}-clear", b"\033[H\033[2J")
    # Preserve intervening text between disjoint positions.
    frame("gap", b"\033[5;50HX\033[H" + transfers["rgb"])
    frame("gap-move", b"\033[1;51H" + move)
    frame("gap-clear", b"\033_Ga=d,d=A,q=2\033\\\033[H\033[2J")
    frame("sixel", b"\033[3;2H\033Pq#1;2;100;0;0#1!24~-!24~\033\\")
    frame("sixel-erased", b"\033[H\033[2J")
    # Force changes faster than Present completions, then force a full repaint.
    for i in range(64):
        write(f"\033[48;2;{i};50;120m\033[2J\033[H{i}".encode())
        barrier()
    frame("burst")
    # Updating the inactive pane must leave the other pane and both headers intact.
    write(b"\033]2;test pane\007\033[0m\033[H\033[2J")
    barrier()
    subprocess.run([os.environ["TEST_APUS"], "split", "right"], check=True, timeout=5)
    frame("split", b"\033[2;2Hstatic", 0.3)
    if os.get_terminal_size().columns >= 100:
        raise RuntimeError("Split pane missing")
    frame("split-edit", b"\033[3;3Hstatic")
    frame("split-erase", b"\033[3;3H\033[K")
    small = move.replace(b"c=48,r=12", b"c=20,r=6")
    frame("split-image", b"\033[6;1H" + transfers["rgb"] + small)
    frame("split-move", b"\033[7;5H" + small)
    write(b"\033_Ga=d,d=A,q=2\033\\")
    (folder.parent / "done").touch()
    for _ in range(100):
        if os.get_terminal_size() == (100, 30):
            break
        time.sleep(0.02)
    else:
        raise RuntimeError("Split pane failed to close")
    frame("resync", b"\033[0m\033[H\033[2J" + b"abcdefghijklmnopqrst" * 50)
    conn.close()


def compare(binary, before):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        shell = root / "idle-pane"
        shell.write_text("""#!/bin/sh
printf '\\033[?25lunchanged'
while [ ! -e "$XDG_CONFIG_HOME/done" ]; do sleep 0.02; done
""")
        shell.chmod(0o700)
        for enabled in ("0", "1"):
            (root / "done").unlink(missing_ok=True)
            folder = root / enabled
            folder.mkdir()
            env = dict(os.environ, XDG_CONFIG_HOME=tmp, APUS_BACKEND="x11", XMODIFIERS="@im=none",
                       APUS_STATS="1", APUS_X11_BLIT=enabled, SHELL=str(shell))
            app = before if before and enabled == "0" else binary
            env["TEST_APUS"] = str(Path(app).resolve())
            proc = subprocess.run([app, sys.executable, "-B", str(Path(__file__).resolve()),
                                   "--capture", str(folder)], env=env, check=True,
                                  stderr=subprocess.PIPE, text=True, timeout=60)
            if (folder / "failure").exists() or not (folder / "resync").exists():
                raise RuntimeError((folder / "failure").read_text() if (folder / "failure").exists()
                                   else proc.stderr)
            patches = re.findall(r"^Apus X11 blit (\d+x\d+)$", proc.stderr, re.MULTILINE)
            if enabled == "1":
                if "20x22" not in patches or "490x264" not in patches or "240x154" not in patches:
                    raise RuntimeError(f"Missing text, image or split-pane updates: {patches}")
            elif patches:
                raise RuntimeError("Unexpected local updates in the Vulkan reference")
        failures = []
        frames = sorted((root / "0").iterdir())
        for path in frames:
            before = zlib.decompress(path.read_bytes())
            after = zlib.decompress((root / "1" / path.name).read_bytes())
            if before != after:
                error = [abs(a - b) for a, b in zip(before, after) if a != b]
                failures.append((path.name, len(error), max(error)))
        print(f"Compared {len(frames)} frames, {len(patches)} local updates")
        if failures:
            raise AssertionError(f"Frame, differing bytes, max difference: {failures}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", nargs="?", default="target/release/apus")
    parser.add_argument("--before", help="use an older build as the Vulkan reference")
    parser.add_argument("--capture", type=Path, help=argparse.SUPPRESS)
    args = parser.parse_args()
    if args.capture:
        try:
            capture(args.capture)
        except Exception:
            (args.capture.parent / "done").touch()
            (args.capture / "failure").write_text(traceback.format_exc())
            raise
    else:
        compare(args.binary, args.before)
