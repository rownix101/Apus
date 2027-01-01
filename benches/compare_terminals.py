"""Run the four-terminal comparison in a private Mutter session.

From the repository root, build Apus first, then run
    python3 benches/compare_terminals.py --out target/terminals
Requires Linux, Mutter, XWayland, dbus-run-session, PyGObject, python-xlib,
kitty, Alacritty and Ghostty. The output directory must be new.
Use --groups load for the additional scrolling and key echo tests.
"""

import argparse
import csv
import fcntl
import json
import os
import re
import select
import statistics
import struct
import subprocess
import sys
import termios
import time
import tty
from collections import defaultdict
from pathlib import Path

import startup
import wayland_latency
from compare_pty import collect
from pty_throughput import CASES, UNICODE_CASES, image_cases, wait_for_grid, write
from wayland_soak import private_mutter

HERE = Path(__file__).resolve().parent
TERMINALS = ("apus", "kitty", "alacritty", "ghostty")
GROUPS = ("startup", "scroll", "pty", "keys", "images", "native", "pixels")
# Each terminal runs once in each position, following each other terminal once.
ORDERS = ((0, 1, 2, 3), (1, 3, 0, 2), (2, 0, 3, 1), (3, 2, 1, 0))
KEYS = ("text", "cursor", "background")
MOVES = ("move", "glide")


def commands(apus, backend):
    # Match the measured grid, including pixel dimensions. GTK can otherwise
    # include the title bar in the requested height on Linux.
    return {
        "apus": [str(apus)],
        "kitty": ["kitty", "-c", "NONE", "-o", f"linux_display_server={backend}",
                  "-o", "remember_window_size=no", "-o", "initial_window_width=100c",
                  "-o", "initial_window_height=30c", "-o", "scrollback_lines=10000",
                  "-o", "modify_font=cell_width 1px", "-o", "modify_font=cell_height 2px"],
        "alacritty": ["alacritty", "--config-file", "/dev/null",
                      "-o", "window.dimensions.columns=100", "-o", "window.dimensions.lines=30",
                      "-o", "scrolling.history=10000", "-o", "font.offset.x=1", "-e"],
        "ghostty": ["ghostty", "--config-default-files=false", "--gtk-single-instance=false",
                    "--window-width=100", "--window-height=30", "--gtk-titlebar=false",
                    "--adjust-cell-height=1", "--scrollback-limit-lines=10000", "-e"],
    }


def probe(output):
    """Run as a direct PTY child. Require a DSR even for a negative graphics result."""
    wait_for_grid()
    old = termios.tcgetattr(0)
    try:
        tty.setraw(0)
        size = struct.unpack("HHHH", fcntl.ioctl(1, termios.TIOCGWINSZ, bytes(8)))
        write(b"\033_Ga=q,i=31,f=24,s=1,v=1;AAAA\033\\\033[6n")
        reply = b""
        deadline = time.monotonic() + 3
        while not re.search(rb"\033\[\d+;\d+R", reply):
            if not select.select([0], [], [], max(0, deadline - time.monotonic()))[0]:
                raise TimeoutError("Missing cursor report during graphics probe")
            data = os.read(0, 512)
            if not data or len(reply) > 4096:
                raise RuntimeError("Unexpected probe reply")
            reply += data
        # Also allow clients that send the graphics reply after the DSR.
        if select.select([0], [], [], .1)[0]:
            reply += os.read(0, 512)
    finally:
        termios.tcsetattr(0, termios.TCSANOW, old)
    Path(output).write_text(json.dumps({
        "size": size, "parent": os.getppid(), "reply": reply.decode("ascii"),
        "version": os.getenv("TERM_PROGRAM_VERSION"),
        "graphics": b"\033_Gi=31;OK\033\\" in reply,
    }) + "\n")


def terminal_env(base, backend):
    env = dict(base, GDK_BACKEND=backend, PYTHONDONTWRITEBYTECODE="1")
    for key in list(env):
        if key.startswith("APUS_") or key == "WAYLAND_DEBUG":
            del env[key]
    if backend == "x11":
        env.pop("WAYLAND_DISPLAY")
        env["APUS_BACKEND"] = "x11"
    else:
        env.pop("DISPLAY", None)
        env.pop("XAUTHORITY", None)
    return env


def child(command, env, path, script, *args):
    with path.with_suffix(".log").open("w") as log:
        proc = subprocess.Popen([*command, sys.executable, "-B", HERE / script, *args],
                                env=env, stdout=log, stderr=log)
        try:
            if proc.wait(timeout=90) or not path.is_file() or not path.stat().st_size:
                raise RuntimeError(f"Terminal exited {proc.returncode} or did not produce {path}")
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait()
    return proc.pid


def preflight(command, env, label, backend):
    path = Path(f"probe-{backend}-{label}.json").resolve()
    pid = child(command, env, path, "compare_terminals.py", "--probe", path)
    result = json.loads(path.read_text())
    if result["parent"] != pid:
        raise RuntimeError(f"{label} is not the PTY child's parent, cannot measure its PSS")
    if result["size"] != [30, 100, 1000, 660]:
        raise ValueError(f"{backend} {label} reported {result['size']}, expected 30x100, 1000x660 px. "
                         "Check the cell offsets in commands().")
    print(backend, label, "100x30, 1000x660 px, graphics", result["graphics"], flush=True)
    return result["graphics"]


def schedule(rounds, include=TERMINALS, *, terminals=TERMINALS):
    orders = ORDERS
    if "before" in terminals:
        # Each ordering of Apus, Ghostty and the baseline occurs once.
        orders = ((0, 1, 2), (1, 2, 0), (2, 0, 1), (2, 1, 0), (1, 0, 2), (0, 2, 1))
    for i in range(rounds):
        for index in orders[i % len(orders)]:
            if terminals[index] in include:
                yield i + 1, terminals[index]


def checked_rows(path, label, run, cases, n):
    expected = {(case, sample) for case in cases for sample in range(1, n + 1)}
    rows = defaultdict(list)
    with path.open(newline="") as f:
        for row in csv.DictReader(f):
            key = row["case"], int(row["sample"])
            if row["label"] != label or int(row["run"]) != run or key not in expected:
                raise ValueError(f"Unexpected sample in {path}: {row}")
            expected.remove(key)
            rows[row["case"]].append(float(row["ms"]))
    if expected:
        raise ValueError(f"Missing {len(expected)} samples in {path}")
    return rows


def scroll(path):
    with path.open(newline="") as f:
        rows = list(csv.DictReader(f))
    totals = [*range(1002), 10000, 60000]
    if (len(rows) != len(totals) or any(
        (int(r["columns"]), int(r["rows"]), int(r["total"]), int(r["count"]))
        != (100, 30, t, t - (totals[i-1] if i else 0))
        for i, (r, t) in enumerate(zip(rows, totals))
    )):
        raise ValueError(f"Unexpected scrollback sequence in {path}")
    yield "line", "us", [float(r["us"]) for r in rows[1:1002]]
    yield "batch", "ms", [float(rows[-1]["us"]) / 1000]
    for index in (0, 40, -2):
        for name in ("pss", "anon"):
            row = rows[index]
            yield f"{name}_{row['total']}", "MiB", [int(row[f"{name}_kib"]) / 1024]


class Results:
    def __init__(self, log):
        self.log = log
        self.writer = csv.writer(log)
        self.writer.writerow(["metric", "unit", "label", "run", "sample", "value"])
        self.data = defaultdict(list)

    def record(self, name, unit, label, run, values):
        for i, value in enumerate(values, 1):
            self.writer.writerow([name, unit, label, run, i, value])
            self.data[name, unit, label].append(value)
        self.log.flush()

    def summarize(self):
        with open("summary.csv", "w", newline="") as log:
            writer = csv.writer(log)
            writer.writerow(["metric", "unit", "label", "n", "p50", "p95"])
            for (name, unit, label), values in sorted(self.data.items()):
                p50 = statistics.median(values)
                p95 = statistics.quantiles(values, n=100)[94] if len(values) >= 20 else None
                writer.writerow([name, unit, label, len(values), f"{p50:.3f}",
                                 f"{p95:.3f}" if p95 is not None else ""])


def run_wayland(groups, rounds, cmd, env, images, results):
    if "startup" in groups:
        root = env["XDG_CONFIG_HOME"]
        for args in cmd.values():
            startup.launch(args[0], root, options=args[1:], environ=env)
        for n, label in schedule(3 * rounds):
            args = cmd[label]
            ms = startup.launch(args[0], root, options=args[1:], environ=env)
            results.record("startup", "ms", label, n, [ms])
        print("Startup complete", flush=True)

    if "scroll" in groups:
        for case, text in (("empty", ""), ("short", "a very short line")):
            for n, label in schedule(rounds):
                path = Path(f"scroll-{case}-{label}-{n}.csv").resolve()
                child(cmd[label], env, path, "scrollback.py", "--wait-grid", "--text", text, "--output", path)
                for metric, unit, values in scroll(path):
                    results.record(f"{case}_{metric}", unit, label, n, values)
            print("Scrollback", case, "complete", flush=True)

    if "pty" in groups:
        for group, option, units in (("text", [], CASES), ("unicode", ["--unicode-detail"], UNICODE_CASES),
                                     ("images", ["--images"], image_cases())):
            for n, label in schedule(rounds, images if group == "images" else cmd, terminals=tuple(cmd)):
                path = Path(f"pty-{group}-{label}-{n}.csv").resolve()
                child(cmd[label], env, path, "pty_throughput.py", "--wait-grid", *option,
                      "--rounds", "6", "--mib", "8", "--label", label, "--output", path)
                values = {case: {label: []} for case in units}
                collect(path, label, units, values)
                for case in units:
                    results.record(f"pty_{case}", "MiB/s", label, n, values[case][label])
            print("Throughput", group, "complete", flush=True)


def run_native(rounds, cmd, env, images, results):
    traced = dict(env, WAYLAND_DEBUG="client")
    with open("native.csv", "w", newline="") as f:
        writer = csv.writer(f)
        writer.writerow(wayland_latency.FIELDS)
        for n, label in schedule(rounds):
            print("Wayland latency", n, label, flush=True)
            cases = KEYS + MOVES if label in images else KEYS
            start = (n - 1) % len(cases)
            rows = wayland_latency.measure(traced, cmd[label], label, n, 50,
                                           cases[start:] + cases[:start])
            writer.writerows(rows)
            f.flush()
            for case in cases:
                measured = [r for r in rows if r[2:4] == [case, "measured"]]
                if len(measured) != 50:
                    raise ValueError(f"Incomplete Wayland run for {label} {case}")
                if case in KEYS:
                    results.record(f"key_to_pty_{case}", "us", label, n, [r[-3] for r in measured])
                    results.record(f"pty_to_commit_{case}", "us", label, n, [r[-2] for r in measured])
                column = -2 if case in MOVES else -1
                results.record(f"wayland_{case}", "us", label, n, [r[column] for r in measured])


def run_x11(groups, rounds, cmd, env, images, results):
    # python-xlib reads the auth path from the driver's own environment.
    os.environ["XAUTHORITY"] = env["XAUTHORITY"]
    if "keys" in groups:
        import input_latency
        with open("keys.csv", "w", newline="") as f:
            writer = csv.writer(f)
            writer.writerow(["label", "run", "case", "phase", "sample", "action", "ms"])
            for n, label in schedule(rounds):
                for i in range(len(KEYS)):
                    case = KEYS[(n - 1 + i) % len(KEYS)]
                    print("XWayland", n, label, case, flush=True)
                    raw = []
                    args = cmd[label]
                    times, _ = input_latency.measure(
                        args[0], options=args[1:], private_env=env, poll_us=50, raw=raw,
                        cursor=case == "cursor", text=case == "text", jitter_seed=n)
                    for j, (action, ms) in enumerate(raw):
                        phase, sample = ("warmup", j + 1) if j < 2 else ("measured", j - 1)
                        writer.writerow([label, n, case, phase, sample, action, ms])
                    f.flush()
                    results.record(f"x11_{case}", "ms", label, n, times)
    if "images" in groups:
        cases = (*image_cases(), *MOVES)
        for n, label in schedule(rounds, images):
            print("XWayland images", n, label, flush=True)
            path = Path(f"images-{label}-{n}.csv").resolve()
            child(cmd[label], env, path, "image_latency.py", "--run", str(n), "--jitter-seed", str(n),
                  "--label", label, "--output", path)
            for case, values in checked_rows(path, label, n, cases, 50).items():
                results.record(f"x11_{case}", "ms", label, n, values)

    if "pixels" in groups:
        import image_pixels

        for label in TERMINALS:
            print("XWayland pixels", label, flush=True)
            path = Path(f"pixel-check-{label}.csv").resolve()
            child(cmd[label], env, path, "image_pixels.py", label, path)
        image_pixels.compare(TERMINALS, images)
    if "load" in groups:
        import emoji_scroll

        cases = ("ascii", "emoji", "mixed", "cold")
        for n, label in schedule(rounds):
            for i in range(len(cases)):
                case = cases[(n - 1 + i) % len(cases)]
                print("XWayland under load", n, label, case, flush=True)
                raw = []
                stats = emoji_scroll.run(cmd[label][0], case, options=cmd[label][1:],
                                         private_env=env, raw=raw)
                Path(f"load-{case}-{label}-{n}.json").write_text(json.dumps(stats) + "\n")
                if case == "cold":
                    results.record("load_cold", "ms", label, n, [stats["echo_ms"]])
                else:
                    results.record(f"load_{case}", "ms", label, n, raw)
                    results.record(f"markers_{case}", "Hz", label, n, [stats["fps"]])
                    results.record(f"lines_{case}", "lines/s", label, n, [stats["lines_s"]])


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--apus", type=Path, default=Path("target/release/apus"))
    parser.add_argument("--before", type=Path,
                        help="compare PTY throughput with an earlier Apus and Ghostty (default: 6 rounds)")
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--groups", nargs="+", choices=(*GROUPS, "load"),
                        help="run selected groups (default: all except load)")
    parser.add_argument("--rounds", type=int)
    args = parser.parse_args()
    if args.before:
        if args.groups and args.groups != ["pty"]:
            parser.error("--before measures PTY throughput only")
        args.before = args.before.resolve(strict=True)
        args.groups = ["pty"]
    args.groups = args.groups or GROUPS
    if args.rounds is None:
        args.rounds = 6 if args.before else 4
    if args.rounds < 1:
        parser.error("--rounds must be positive")
    apus = args.apus.resolve(strict=True)
    args.out.mkdir(parents=True, exist_ok=False, mode=0o700)
    os.chdir(args.out)
    print("Output", Path.cwd(), flush=True)
    x11 = bool({"keys", "images", "pixels", "load"} & set(args.groups))
    with private_mutter(xwayland=x11) as base, open("samples.csv", "w", newline="") as log:
        results = Results(log)
        env = terminal_env(base, "wayland")
        cmd = commands(apus, "wayland")
        if args.before:
            cmd = {"apus": cmd["apus"], "ghostty": cmd["ghostty"], "before": [str(args.before)]}
        images = {label for label in cmd if preflight(cmd[label], env, label, "wayland")}
        app_version = json.loads(Path("probe-wayland-apus.json").read_text())["version"]
        with open("versions.txt", "w") as versions:
            print("Apus", app_version, file=versions)
            if args.before:
                version = json.loads(Path("probe-wayland-before.json").read_text())["version"]
                print("Apus baseline", version, file=versions)
            for name in (*TERMINALS[1:], "mutter"):
                if name != "mutter" and name not in cmd:
                    continue
                output = subprocess.check_output([name, "--version"], stderr=subprocess.STDOUT, text=True)
                print(output.strip().splitlines()[0], file=versions)
        if x11:
            xenv = terminal_env(base, "x11")
            xcmd = commands(apus, "x11")
            ximages = {label for label in xcmd if preflight(xcmd[label], xenv, label, "x11")}
            if images != ximages:
                raise ValueError("Graphics support differs between backends, see probe logs")
        run_wayland(args.groups, args.rounds, cmd, env, images, results)
        if "native" in args.groups:
            run_native(args.rounds, cmd, env, images, results)
        if x11:
            run_x11(args.groups, args.rounds, xcmd, xenv, images, results)
        if results.data:
            results.summarize()
            print("Summary", Path("summary.csv").resolve(), flush=True)
        if "pixels" in args.groups:
            print("Pixel comparison", Path("pixels.csv").resolve(), flush=True)


if __name__ == "__main__":
    if sys.argv[1:2] == ["--probe"]:
        probe(sys.argv[2])
    else:
        main()
