#!/usr/bin/python3
"""Time synthetic key delivery, a PTY reply and the next content commit.

Requires a private headless Mutter, dbus-run-session, PyGObject and a
libwayland with HH:MM:SS.us client traces. No input reaches the host session.
This measures the client with tracing enabled, excluding compositor paint
and scanout. Run from the repository root with a new output directory.

    python3 benches/wayland_latency.py --out target/latency-run --compare-kitty
"""

import argparse
from bisect import bisect_left
import csv
import os
from pathlib import Path
import re
import statistics
import subprocess
import sys
import time
import tty

from pty_throughput import barrier, image_cases, wait_for_grid, write
from wayland_soak import PRESS, private_mutter, remote_session, wait_for

CASES = ("background", "cursor", "text", "move", "glide")
CODES = {char: row + i for row, letters in [(16, "qwertyuiop"), (30, "asdfghjkl"),
                                           (44, "zxcvbnm")] for i, char in enumerate(letters)}
CODES.update({" ": 57, "\x7f": 14})
MOVE = b"\033_Ga=p,i=1,p=1,C=1,q=1,c=48,r=12\033\\"
FIELDS = ("label", "run", "case", "phase", "sample", "action", "change",
          "key_to_pty_us", "pty_to_commit_us", "key_to_commit_us")


def steps(case, count):
    """Return the exact input codes, expected PTY bytes and replies for both peers."""
    if case == "text":
        keys = "x\x7f" + "".join(w + "\x7f" * len(w) for w in ("build", "hello", "cargo", "print", "clear"))
        for i in range(2 + count):
            ch = keys[i] if i < len(keys) else keys[2 + (i - 2) % (len(keys) - 2)]
            yield CODES[ch], ch.encode(), b"\b \b" if ch == "\x7f" else ch.encode()
    elif case == "cursor":
        for i in range(2 + count):
            yield (14, b"\x7f", b"\b") if i % 2 else (57, b" ", b" ")
    else:
        for i in range(count + (2 if case == "background" else 6)):
            if case == "background":
                level = "0" if i % 2 else "255"
                output = f"\033[48;2;{level};{level};{level}m\033[2J".encode()
            else:
                x = 50 * (i % 2) if case == "move" else abs(50 - (i + 1) % 100)
                output = f"\033[1;{x + 1}H".encode() + MOVE
            yield 63 + i % 2, b"\033[17~" if i % 2 else b"\033[15~", output


def client(prefix, count, cases):
    tty.setraw(0)
    wait_for_grid()
    rgb = image_cases()["rgb"]
    rows = []
    for case in cases:
        write(b"\033[?25l\033[38;2;255;255;255;48;2;0;0;0m\033[H\033[2J")
        if case in ("cursor", "text"):
            write(b"\033[6 q\033[?25h")
        elif case in ("move", "glide"):
            write(b"\033[1;51H" + rgb)
        barrier()
        actions = list(steps(case, count))
        Path(f"{prefix}-{case}").write_text("ready")
        for i, (code, key, output) in enumerate(actions):
            received = sys.stdin.buffer.read(len(key))
            if received != key:
                raise RuntimeError(f"{case} {i}: expected {key!r}, got {received!r}")
            stamp = time.time_ns()
            write(output)
            rows.append((case, i, code, stamp))
        # Keep the following reset out of this case's final sample.
        time.sleep(.15)
    with open(prefix + ".pty", "w", newline="") as log:
        csv.writer(log).writerows(rows)


STAMP = re.compile(r"^\[(\d+):(\d+):(\d+)\.(\d+)\]")
TOP = re.compile(r"\.get_xdg_surface\(.*(wl_surface[#@]\d+)\)")
SUB = re.compile(r"\.get_subsurface\(new id (wl_subsurface[#@]\d+), (wl_surface[#@]\d+), (wl_surface[#@]\d+)\)")
REQUEST = re.compile(r"\b(wl_(?:sub)?surface[#@]\d+)\.(attach|commit|set_position|destroy)\(")


def timeline(lines, epoch_us):
    """Track one xdg-toplevel and its synchronized subsurfaces, including position-only commits."""
    keys, commits = [], []
    serials = set()
    parent = None
    subs = {}
    attached = set()
    pending = None
    for line in lines:
        m = STAMP.match(line)
        if not m:
            continue
        hour, minute, sec, frac = m.groups()
        clock = ((int(hour) * 60 + int(minute)) * 60 + int(sec)) * 1_000_000 + int(frac.ljust(6, "0")[:6])
        stamp = clock + round((epoch_us - clock) / 86_400_000_000) * 86_400_000_000
        if key := PRESS.search(line):
            # Apus listens on two keyboard objects for the same seat.
            serial, code = key.groups()
            if code != "29" and serial not in serials:
                serials.add(serial)
                keys.append((stamp, int(code)))
        if not parent and (top := TOP.search(line)):
            parent = top[1]
        if not parent or " -> " not in line:
            continue
        if (sub := SUB.search(line)) and sub[3] == parent:
            subs[sub[1]] = sub[2]
        if not (request := REQUEST.search(line)):
            continue
        obj, method = request.groups()
        if method == "destroy":
            subs.pop(obj, None)
            attached.discard(obj)
        elif method == "set_position" and obj in subs:
            pending = pending or "position"
        elif method == "attach" and ".attach(wl_buffer" in line:
            attached.add(obj)
        elif method == "commit":
            if obj == parent:
                if obj in attached or pending:
                    commits.append((stamp, "frame" if obj in attached else pending))
                pending = None
            elif obj in subs.values() and obj in attached:
                pending = "layer"
            attached.discard(obj)
    if not parent or not keys or not commits:
        raise RuntimeError("Missing Wayland events. Check libwayland timestamp format and trace.")
    return keys, commits


def samples(prefix, label, run, count, cases):
    with open(prefix + ".pty") as log:
        entries = list(csv.reader(log))
    expected = [(case, i, code) for case in cases for i, (code, _, _) in enumerate(steps(case, count))]
    if [(c, int(i), int(k)) for c, i, k, _ in entries] != expected:
        raise ValueError(f"Incomplete PTY data for {prefix}")
    with open(prefix + ".trace", errors="replace") as trace:
        keys, commits = timeline(trace, int(entries[0][-1]) // 1000)
    if [code for _, code in keys] != [code for _, _, code in expected]:
        raise ValueError(f"Unexpected Wayland input sequence for {prefix}")
    rows = []
    for i, (case, index, _, ns) in enumerate(entries):
        key, code = keys[i]
        pty = int(ns) // 1000
        j = bisect_left(commits, (pty, ""))
        if j >= len(commits) or pty < key or (i + 1 < len(keys) and commits[j][0] >= keys[i + 1][0]):
            raise ValueError(f"Missing or out-of-order commit for {prefix} {case} {index}")
        end, kind = commits[j]
        warm = 6 if case in ("move", "glide") else 2
        phase = "warmup" if int(index) < warm else "measured"
        num = int(index) + 1 - (0 if phase == "warmup" else warm)
        action = {63: "F5", 64: "F6", 14: "backspace", 57: "space"}.get(code, "letter")
        rows.append([label, run, case, phase, num, action, kind, pty-key, end-pty, end-key])
    return rows


def measure(env, command, label, run, count, cases):
    prefix = f"{label}-{run}"
    with open(prefix + ".trace", "w") as trace:
        child = [sys.executable, "-B", str(Path(__file__).resolve()), "--client", prefix, str(count), *cases]
        app = subprocess.Popen([*command, *child], env=env, stderr=trace)
        try:
            wait_for(Path(f"{prefix}-{cases[0]}"), app)
            send = remote_session(app)

            def press(code):
                send("NotifyKeyboardKeycode", "ub", code, True)
                send("NotifyKeyboardKeycode", "ub", code, False)

            send("Start")
            time.sleep(.3)
            press(29)  # Establish focus with Ctrl before collecting samples.
            for case in cases:
                wait_for(Path(f"{prefix}-{case}"), app)
                time.sleep(.3)
                for code, _, _ in steps(case, count):
                    press(code)
                    time.sleep(.042)
            send("Stop")
            if app.wait(timeout=5):
                raise RuntimeError(f"{prefix} exited with {app.returncode}")
        finally:
            if app.poll() is None:
                app.kill()
                app.wait()
    return samples(prefix, label, run, count, cases)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("binary", type=Path, nargs="?", default=Path("target/release/apus"))
    parser.add_argument("--compare-kitty", action="store_true")
    parser.add_argument("--kitty-cell-adjust", nargs=2, metavar=("WIDTH", "HEIGHT"))
    parser.add_argument("--before", type=Path)
    parser.add_argument("--rounds", type=int, default=4)
    parser.add_argument("--samples", type=int, default=50)
    parser.add_argument("--cases", nargs="+", choices=CASES, default=list(CASES))
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    if args.rounds < 1 or args.samples < 2 or len(set(args.cases)) != len(args.cases):
        parser.error("use positive rounds, at least two samples and distinct cases")
    commands = {"apus": [args.binary.resolve(strict=True)]}
    if args.compare_kitty:
        commands["kitty"] = ["kitty", "-c", "NONE", "-o", "linux_display_server=wayland",
                             "-o", "remember_window_size=no", "-o", "initial_window_width=100c",
                             "-o", "initial_window_height=30c", "-o", "scrollback_lines=10000"]
        if args.kitty_cell_adjust:
            width, height = args.kitty_cell_adjust
            commands["kitty"].extend(["-o", f"modify_font=cell_width {width}",
                                      "-o", f"modify_font=cell_height {height}"])
    elif args.kitty_cell_adjust:
        parser.error("--kitty-cell-adjust requires --compare-kitty")
    if args.before:
        commands["before"] = [args.before.resolve(strict=True)]
    args.out.mkdir(mode=0o700, parents=True, exist_ok=False)
    os.chdir(args.out)
    rows = []
    with private_mutter() as env, open("samples.csv", "w", newline="") as log:
        for key in ("APUS_STATS", "APUS_RENDERER", "APUS_PIPELINE", "APUS_UPLOAD", "APUS_WAYLAND_LAYERS"):
            env.pop(key, None)
        writer = csv.writer(log)
        writer.writerow(FIELDS)
        for i in range(args.rounds):
            order = list(commands)
            if i % 4 >= 2 and len(order) > 2:
                order = order[1:] + order[:1]
            n = i % len(args.cases)
            cases = args.cases[n:] + args.cases[:n]
            for label in reversed(order) if i % 2 else order:
                print(f"{label} round {i+1}", flush=True)
                data = measure(env, commands[label], label, i + 1, args.samples, cases)
                writer.writerows(data)
                log.flush()
                rows.extend(data)
    for label in commands:
        for case in args.cases:
            data = [r for r in rows if r[0] == label and r[2:4] == [case, "measured"]]
            column = -2 if case in ("move", "glide") else -1
            times = [r[column] for r in data]
            print(f"{label} {case} {FIELDS[column]} n={len(times)} "
                  f"median={statistics.median(times):.1f} p95={statistics.quantiles(times, n=100)[94]:.1f}")


if __name__ == "__main__":
    if sys.argv[1:2] == ["--client"]:
        client(sys.argv[2], int(sys.argv[3]), sys.argv[4:])
    else:
        main()
