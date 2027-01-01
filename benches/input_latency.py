"""Measure synthetic X11 key delivery through PTY response and window readback."""
import csv
import os
import random
import secrets
import statistics
import subprocess
import sys
import tempfile
import time

from Xlib import XK, X, display, protocol

CHILD = r"""
import os, sys, tty
tty.setraw(0)
print("\033]2;" + sys.argv[1] + "\007\033[?25l\033[48;2;0;0;0m\033[2J",flush=True)
while True:
    key = sys.stdin.buffer.read(5)
    if key not in (b"\033[15~", b"\033[17~"):
        print("\033]2;unexpected input\007",flush=True)
        sys.stdin.buffer.read(1)
        sys.exit(1)
    c = "255" if key == b"\033[15~" else "0"
    os.write(1, f"\033[48;2;{c};{c};{c}m\033[2J".encode())
"""


EDIT_CHILD = r"""
import os, sys, tty
tty.setraw(0)
cursor = sys.argv[2] == 'cursor'
mode = "\033[6 q"
# Keep a gap between the red calibration cell and a beam straddling a cell edge.
os.write(1, ("\033]2;" + sys.argv[1] + "\007" + mode +
             "\033[38;2;255;255;255;48;2;0;0;0m\033[2J\033[6;8H"
             "\033[48;2;255;0;0m \033[48;2;0;0;0m\033[6;10H").encode())
while True:
    key = os.read(0, 1)
    if key == b"\x7f":
        os.write(1, b"\b" if cursor else b"\b \b")
    elif (cursor and key == b" ") or (not cursor and b"a" <= key <= b"z"):
        os.write(1, key)
    else:
        os.write(1, b"\033]2;unexpected input\007")
        sys.exit(1)
"""


def calibration_cell(window):
    geometry = window.get_geometry()
    w, h = geometry.width // 5, geometry.height // 3
    data = window.get_image(0, 0, w, h, X.ZPixmap, 0xffffffff).data
    if len(data) != w * h * 4:
        raise RuntimeError("Expected a 32-bit X11 pixel layout")
    pixels = [divmod(i, w) for i, r in enumerate(data[2::4])
              if r == 255 and data[4*i:4*i+2] == b"\0\0"]
    if not pixels:
        raise RuntimeError("Missing red calibration cell")
    ys, xs = zip(*pixels)
    width, height = max(xs) - min(xs) + 1, max(ys) - min(ys) + 1
    if width * height != len(pixels) or width <= 3 or max(xs) + 5 * width + 1 >= geometry.width:
        raise RuntimeError("Ambiguous calibration marker")
    return min(xs), min(ys), width, height


def input_area(window):
    left, y, width, height = calibration_cell(window)
    x = left + 2 * width
    # Ghostty places the beam one pixel to the left of the insertion cell.
    stripe = window.get_image(x - 2, y + height // 2, 5, 1, X.ZPixmap, 0xffffffff).data
    offset = next((i for i, value in enumerate(stripe[::4]) if value > 32), None)
    if offset is None:
        raise RuntimeError("Missing initial caret")
    return x + offset - 2, y, width, height


def edits():
    # Warm up one insert/delete pair, then type and erase five short words.
    for word in ("x", "build", "hello", "cargo", "print", "clear"):
        for i, char in enumerate(word):
            yield ord(char), i, True
        for i in reversed(range(len(word))):
            yield XK.XK_BackSpace, i, False


def action_name(symbol):
    return {XK.XK_F5: "F5", XK.XK_F6: "F6", XK.XK_space: "space",
            XK.XK_BackSpace: "backspace"}.get(symbol, "insert")


def start_keyboard(proc):
    from wayland_soak import remote_session
    remote = remote_session(proc)
    remote("Start")
    time.sleep(.2)
    # A modifier establishes focus without sending bytes to the PTY.
    remote("NotifyKeyboardKeycode", "ub", 29, True)
    remote("NotifyKeyboardKeycode", "ub", 29, False)
    time.sleep(.2)
    return remote


def finish_keyboard(proc, conn, remote):
    try:
        if remote and proc.poll() is None:
            remote("Stop")
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()
        conn.close()


def measure(binary, cursor=False, poll_us=500, *, options=(), config=None, text=False,
            raw=None, private_env=None, jitter_seed=None):
    mode = "cursor" if cursor else "text" if text else "background"
    # Only the private comparison driver supplies a PID-checked Mutter session.
    d = display.Display(private_env["DISPLAY"] if private_env else None)
    gap = random.Random(jitter_seed) if jitter_seed is not None else None
    root = d.screen().root
    title = "apus-latency-" + secrets.token_hex(10)
    env = dict(private_env or os.environ, APUS_BACKEND="x11")
    if config is not None:
        env["XDG_CONFIG_HOME"] = config
        for option in ("APUS_STATS", "APUS_RENDERER", "APUS_PIPELINE", "APUS_X11_BLIT", "APUS_UPLOAD"):
            env.pop(option, None)
    proc = subprocess.Popen(
        [binary, *options, sys.executable, "-c", EDIT_CHILD if cursor or text else CHILD, title, mode],
        env=env,
    )
    remote = None
    try:
        for _ in range(100):
            time.sleep(0.05)
            clients = root.get_full_property(d.intern_atom("_NET_CLIENT_LIST"), X.AnyPropertyType)
            if clients is None:
                continue
            candidates = (d.create_resource_object("window", x) for x in clients.value)
            windows = [w for w in candidates if w.get_wm_name() == title]
            if len(windows) == 1:
                break
        else:
            raise RuntimeError("Could not locate the benchmark window")
        window = windows[0]
        time.sleep(0.3)
        geometry = window.get_geometry()
        interval = poll_us / 1_000_000

        if private_env:
            remote = start_keyboard(proc)

        def send(evt):
            if remote:
                # X11 keycodes use the evdev code plus eight.
                remote("NotifyKeyboardKeycode", "ub", code - 8, evt == protocol.event.KeyPress)
                return
            event = evt(time=int(time.monotonic() * 1000) & 0xffffffff,
                        root=root, window=window, child=X.NONE,
                        root_x=0, root_y=0, event_x=0, event_y=0,
                        state=0, detail=code, same_screen=1)
            window.send_event(event, event_mask=0)
            d.flush()

        if cursor or text:
            x, y, width, height = input_area(window)
        if text:
            steps = list(edits())
        elif cursor:
            steps = [(XK.XK_space, 1, True), (XK.XK_BackSpace, 0, True)] * 26
        else:
            steps = [(XK.XK_F5, 0, True), (XK.XK_F6, 0, False)] * 26
        samples = []
        for symbol, col, lit in steps:
            code = d.keysym_to_keycode(symbol)
            if not code:
                raise RuntimeError(f"Keysym {symbol} is unavailable")
            if text:
                probe = (x + col * width, y, width + 1, height)
            elif cursor:
                probe = (x, y + height // 2, width + 1, 1)
            else:
                probe = (150, 160, 1, 1)
            start = time.perf_counter()
            send(protocol.event.KeyPress)
            while time.perf_counter() - start < 2:
                pixel = window.get_image(*probe, X.ZPixmap, 0xffffffff)
                if text:
                    # The steady beam is at the next cell on insert and back
                    # over the erased cell on delete. Also check the glyph
                    # interior, excluding the left edge occupied by the beam.
                    stride = (width + 1) * 4
                    caret = height // 2 * stride + (width * 4 if lit else 0)
                    ready = pixel.data[caret] > 32 and any(
                        max(pixel.data[i + 8:i + width * 4:4]) > 32
                        for i in range(0, len(pixel.data), stride)
                    ) == lit
                elif cursor:
                    ready = pixel.data[col * width * 4] > 32 and pixel.data[(1-col) * width * 4] == 0
                else:
                    ready = pixel.data[:3] == (b"\xff" if lit else b"\0") * 3
                if ready:
                    samples.append((time.perf_counter() - start) * 1000)
                    break
                time.sleep(interval)
            else:
                if window.get_wm_name() != title:
                    raise RuntimeError("Unexpected PTY input")
                # A missing transition invalidates the next probe's starting state.
                raise TimeoutError(f"{mode} sample {len(samples) + 1} timed out")
            send(protocol.event.KeyRelease)
            if len(samples) < len(steps):
                time.sleep(gap.uniform(1 / 60, 2 / 60) if gap else 0.025)
        if raw is not None:
            raw.extend((action_name(symbol), ms) for (symbol, _, _), ms in zip(steps, samples))
        first, samples = samples[0], samples[2:]
        if len(samples) != 50:
            raise RuntimeError(f"Only {len(samples)} samples after warmup")
        print(f"first={first:.3f} ms timeouts=0 n={len(samples)} median={statistics.median(samples):.2f} ms "
              f"p95={statistics.quantiles(samples,n=100)[94]:.2f} ms "
              f"window={geometry.width}x{geometry.height} poll_us={poll_us}")
        return samples, 0
    finally:
        finish_keyboard(proc, d, remote)


if __name__ == "__main__":
    import argparse

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary")
    cases = parser.add_mutually_exclusive_group()
    cases.add_argument("--cursor", action="store_true", help="measure space/backspace caret arrival")
    cases.add_argument("--text", action="store_true", help="measure letters appearing and being erased")
    parser.add_argument("--before", help="optional older Apus binary")
    parser.add_argument("--output", help="save all samples including both warmups as CSV")
    parser.add_argument("--poll-us", type=int, default=500,
                        help="sleep between pixel reads in microseconds (default: 500)")
    parser.add_argument("--kitty-cell-adjust", nargs=2, metavar=("WIDTH", "HEIGHT"),
                        help="kitty cell_width and cell_height adjustments, e.g. 1px 2px")
    parser.add_argument("--compare-kitty", action="store_true",
                        help="alternate four groups with kitty using temporary configurations")
    args = parser.parse_args()
    if args.poll_us < 1:
        parser.error("--poll-us must be positive")
    if args.kitty_cell_adjust and not args.compare_kitty:
        parser.error("--kitty-cell-adjust requires --compare-kitty")
    commands = {"apus": (args.binary, [])}
    if args.compare_kitty:
        options = ["-c", "NONE", "-o", "linux_display_server=x11",
                   "-o", "remember_window_size=no", "-o", "initial_window_width=100c",
                   "-o", "initial_window_height=30c", "-o", "scrollback_lines=10000"]
        if args.kitty_cell_adjust:
            width, height = args.kitty_cell_adjust
            options.extend(["-o", f"modify_font=cell_width {width}",
                            "-o", f"modify_font=cell_height {height}"])
        commands["kitty"] = ("kitty", options)
    if args.before:
        commands["before"] = (args.before, [])
    results = {label: [] for label in commands}
    rows = []
    case = "cursor" if args.cursor else "text" if args.text else "background"
    with tempfile.TemporaryDirectory() as config:
        for run in range(4 if len(commands) > 1 else 1):
            order = list(commands)
            if run >= 2 and len(order) > 2:
                order = order[1:] + order[:1]
            for label in reversed(order) if run % 2 else order:
                binary, options = commands[label]
                print(label, end=" ", flush=True)
                raw = []
                values, _ = measure(binary, args.cursor, args.poll_us, options=options,
                                    config=config if len(commands) > 1 else None,
                                    text=args.text, raw=raw)
                results[label].extend(values)
                for i, (action, ms) in enumerate(raw):
                    phase = "warmup" if i < 2 else "measured"
                    rows.append([label, run + 1, case, phase, i + 1 if i < 2 else i - 1, action, ms])
    if len(commands) > 1:
        for label, values in results.items():
            first = [r[-1] for r in rows if r[0] == label and r[3:5] == ["warmup", 1]]
            print(f"{label} first_median={statistics.median(first):.3f} ms "
                  f"timeouts=0 n={len(values)} median={statistics.median(values):.3f} ms "
                  f"p95={statistics.quantiles(values, n=100)[94]:.3f} ms")
    if args.output:
        with open(args.output, "w", newline="", encoding="utf-8") as out:
            writer = csv.writer(out)
            writer.writerow(["label", "run", "case", "phase", "sample", "action", "ms"])
            writer.writerows(rows)
