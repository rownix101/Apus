"""XWayland PTY scroll + key echo benchmark. Requires python-xlib.
Run: python benches/emoji_scroll.py target/release/apus [case] [rows] [Hz] [seconds]
Use case cold for a single key-triggered burst of new glyphs in a fresh window.
"""

import itertools
import json
import os
import random
import secrets
import select
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from input_latency import calibration_cell, finish_keyboard, start_keyboard
from pty_throughput import wait_for_grid, write
from Xlib import XK, X, display, protocol

now = time.perf_counter


def producer(title, log, case, rows, hz, calibrate=False):
    import tty

    tty.setraw(0)
    if calibrate:
        wait_for_grid()
        write(f"\033]2;{title}\007\033[?25l\033[48;2;0;0;0m\033[2J"
              "\033[6;8H\033[48;2;255;0;0m \033[0m".encode())
        deadline = now() + 10
        while not Path(log + ".ready").exists():
            if now() > deadline:
                raise TimeoutError("No calibration signal")
            time.sleep(.005)
        write(b"\033[H\033[2J")
    cols, height = os.get_terminal_size()
    if case == "cold":
        import unicodedata

        # Pick distinct wide scalars; the key marker follows the same PTY write.
        symbols = [
            chr(i)
            for i in range(0x1F300, 0x1FB00)
            if unicodedata.category(chr(i)) == "So"
            and unicodedata.east_asian_width(chr(i)) == "W"
        ]
        width = cols // 2 - 1
        assert rows * width <= len(symbols) and rows < height
        payload = "".join(
            "".join(symbols[i * width : (i + 1) * width]) + "\r\n" for i in range(rows)
        )
        os.write(
            1, f"\033]2;{title}\007\033[?25l\033[2;{height}r\033[{height};1H".encode()
        )
        if sys.stdin.buffer.read(5) != b"\033[15~":
            raise RuntimeError("unexpected key")
        write((payload + "\033[H\033[48;2;255;255;255m  ").encode())
        sys.stdin.buffer.read(1)
        return
    symbols = {
        "ascii": ["AB", "xy", "78", "cd"],
        "emoji": [chr(i) for i in range(0x1F600, 0x1F650)],
        "mixed": ["😀", "👍🏽", "🚀", "👩‍💻", "🇨🇳", "👨‍👩‍👧‍👦", "❤️", "🏳️‍🌈"],
    }[case]
    lines = [
        (
            "".join(symbols[(i + j) % len(symbols)] for j in range(cols // 2 - 1))
            + "\r\n"
        ).encode()
        for i in range(len(symbols))
    ]
    chunks = [
        b"".join(lines[(i + j) % len(lines)] for j in range(rows))
        for i in range(len(lines))
    ]
    os.write(1, f"\033]2;{title}\007\033[?25l\033[2;{height}r\033[{height};1H".encode())
    due = now()
    i = 0
    with open(log, "w", buffering=1) as out:
        while True:
            if select.select([0], [], [], max(0, due - now()))[0]:
                key = sys.stdin.buffer.read(5)
                received = now()
                if key not in (b"\033[15~", b"\033[17~"):
                    return
                color = 255 if key == b"\033[15~" else 0
                os.write(
                    1,
                    f"\0337\033[H\033[48;2;{color};{color};{color}m  \033[0m\0338".encode(),
                )
                print(received, file=out)
            if now() >= due:
                # Top row contains independent key and scroll markers.
                c = (i * 37) % 256
                marker = (
                    f"\0337\033[1;3H\033[48;2;{c};{255 - c};100m  \033[0m\0338".encode()
                )
                write(chunks[(i * (rows + 1)) % len(chunks)] + marker)
                i += 1
                if i % 10 == 0:
                    print(i, now(), file=out)
                due = max(due + 1 / hz, now())


def summary(values):
    v = sorted(values)
    return [round(v[round((len(v) - 1) * p)] * 1000, 3) for p in (0.5, 0.95, 0.99, 1)]


def run(binary, case="emoji", rows="8", hz="120", seconds="6", *, options=(),
        private_env=None, raw=None):
    d = display.Display(private_env["DISPLAY"] if private_env else None)
    root = d.screen().root
    title = "apus-scroll-" + secrets.token_hex(10)
    env = (private_env or os.environ).copy()
    env.pop("WAYLAND_DISPLAY", None)
    with tempfile.TemporaryDirectory() as tmp:
        log = tmp + "/keys"
        proc = subprocess.Popen(
            [
                binary,
                *options,
                sys.executable,
                os.path.abspath(__file__),
                "--child",
                title,
                log,
                case,
                rows,
                hz,
                *(["calibrate"] if private_env else []),
            ],
            env=env,
        )
        remote = None
        try:
            for _ in range(100):
                time.sleep(0.05)
                clients = root.get_full_property(
                    d.intern_atom("_NET_CLIENT_LIST"), X.AnyPropertyType
                )
                if clients:
                    windows = [
                        d.create_resource_object("window", x) for x in clients.value
                    ]
                    found = [w for w in windows if w.get_wm_name() == title]
                    if found:
                        break
            else:
                raise RuntimeError("benchmark window missing")
            w = found[0]
            x, y = 15, 42
            if private_env:
                time.sleep(.3)
                left, top, width, height = calibration_cell(w)
                if (width, height) != (10, 22):
                    raise RuntimeError(f"Unexpected cell size {width}x{height}")
                x = left - 7 * width + width // 2
                y = top - 5 * height + height // 2
                remote = start_keyboard(proc)
                Path(log + ".ready").touch()
            time.sleep(1)
            g = w.get_geometry()
            frames, sent, echoes = [], [], []
            last = None
            rng = random.Random(42)
            start = next_key = now()
            while now() - start < float(seconds) or len(sent) > len(echoes):
                if len(sent) == len(echoes) and now() >= next_key:
                    white = len(sent) % 2 == 0
                    code = d.keysym_to_keycode(XK.XK_F5 if white else XK.XK_F6)
                    sent.append(now())
                    if remote:
                        remote("NotifyKeyboardKeycode", "ub", code - 8, True)
                        remote("NotifyKeyboardKeycode", "ub", code - 8, False)
                    else:
                        for event in (protocol.event.KeyPress, protocol.event.KeyRelease):
                            w.send_event(
                                event(
                                    time=int(time.monotonic() * 1000) & 0xFFFFFFFF,
                                    root=root,
                                    window=w,
                                    child=X.NONE,
                                    root_x=0,
                                    root_y=0,
                                    event_x=0,
                                    event_y=0,
                                    state=0,
                                    detail=code,
                                    same_screen=1,
                                ),
                                event_mask=0,
                            )
                        d.flush()
                    next_key = sent[-1] + rng.uniform(0.032, 0.058)
                pixels = w.get_image(x, y, 21, 1, X.ZPixmap, 0xFFFFFFFF).data
                t = now()
                if pixels[80:83] != last:
                    frames.append(t)
                    last = pixels[80:83]
                if len(sent) > len(echoes):
                    if pixels[:3] == bytes([255 if white else 0]) * 3:
                        echoes.append(t)
                        if case == "cold":
                            return {
                                "case": case,
                                "size": [g.width, g.height],
                                "rows": int(rows),
                                "echo_ms": round((t - sent[0]) * 1000, 3),
                            }
                    elif t - sent[-1] > 2:
                        raise RuntimeError(
                            f"echo timeout {pixels[:3]} after {len(echoes)} echoes"
                        )
                time.sleep(0.0005)
            with open(log) as f:
                records = [line.split() for line in f]
                received = [float(a[0]) for a in records if len(a) == 1]
                ticks = [
                    (int(i), float(t))
                    for entry in records
                    if len(entry) == 2
                    for i, t in [entry]
                    if float(t) >= start
                ]
                rate = (ticks[-1][0] - ticks[0][0]) / (ticks[-1][1] - ticks[0][1])
            if len(received) != len(sent) or len(frames) < 3:
                raise RuntimeError("Missing PTY replies or scroll markers")
            gaps = [b - a for a, b in itertools.pairwise(frames)]
            if raw is not None:
                raw.extend((b - a) * 1000 for a, b in zip(sent, echoes, strict=True))
            return {
                "case": case,
                "rows": int(rows),
                "hz": int(hz),
                "size": [g.width, g.height],
                "lines_s": round(rate * int(rows)),
                "fps": round(len(gaps) / sum(gaps), 2),
                "frames": len(gaps),
                "over20ms": sum(x > 0.020 for x in gaps),
                "frame_ms": summary(gaps),
                "keys": len(sent),
                "pty_ms": summary([b - a for a, b in zip(sent, received)]),
                "echo_ms": summary([b - a for a, b in zip(sent, echoes)]),
            }
        finally:
            finish_keyboard(proc, d, remote)


if __name__ == "__main__":
    if sys.argv[1] == "--child":
        producer(*sys.argv[2:5], int(sys.argv[5]), int(sys.argv[6]), "calibrate" in sys.argv[7:])
    else:
        print(json.dumps(run(*sys.argv[1:])))
