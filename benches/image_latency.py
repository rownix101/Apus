"""Measure inline image PTY write to X11 window readback. Run inside the terminal."""
import argparse
import csv
import fcntl
import random
import secrets
import struct
import termios
import time
import tty

from Xlib import X, display
from pty_throughput import barrier, image_cases, write


def find_window(d, title):
    root = d.screen().root
    atom = d.intern_atom("_NET_CLIENT_LIST")
    for _ in range(100):
        time.sleep(0.05)
        clients = root.get_full_property(atom, X.AnyPropertyType)
        if clients is None:
            continue
        for xid in clients.value:
            window = d.create_resource_object("window", xid)
            if window.get_wm_name() == title:
                return window
    raise RuntimeError("Cannot locate the test window")


def placements(case, unit, run, count, left):
    # With a moving overlap, one read covers the newly exposed edges on
    # both sides of the image. Reverse direction on alternate runs.
    old = 50 if case != "glide" or run % 2 else 0
    for i in range(count):
        if case == "glide":
            x = abs(50 - (i + 1) % 100)
            if not run % 2:
                x = 50 - x
            probe = (left + min(x, old) * 10 + 5, 140, 481, 1)
        else:
            x = 50 * (i % 2)
            probe = (180, 140, 501, 1)
        pos = f"\033[1;{x + 1}H".encode() if x else b"\033[H"
        yield pos + unit, probe, int(x > old)
        old = x


def measure(args, d):
    title = "image-latency-" + secrets.token_hex(10)
    write(f"\033]2;{title}\007\033[?1049h\033[?25l\033[48;2;0;0;0m\033[2J".encode())
    window = find_window(d, title)
    time.sleep(0.3)
    size = struct.unpack("HHHH", fcntl.ioctl(1, termios.TIOCGWINSZ, bytes(8)))
    if size != (30, 100, 1000, 660):
        raise RuntimeError(f"Expected 30x100 cells, 1000x660 px, got {size}")

    left = (window.get_geometry().width - 1000) // 2
    units = image_cases()
    units["glide"] = units["move"] = b"\033_Ga=p,i=1,p=1,C=1,q=1,c=48,r=12\033\\"
    cases = ["move", "glide"] if args.moves_only else list(units)
    start = (args.run - 1) % len(cases)
    gap = random.Random(args.jitter_seed) if args.jitter_seed is not None else None
    samples = []
    for case in cases[start:] + cases[:start]:
        initial = b"\033[H" if case == "glide" and args.run % 2 == 0 else b"\033[1;51H"
        write(initial + units["rgb"])
        barrier()
        time.sleep(0.1)
        steps = list(placements(case, units[case], args.run, 6 + args.samples, left))
        for i, (packet, probe, side) in enumerate(steps):
            t0 = time.perf_counter_ns()
            write(packet)
            while True:
                line = window.get_image(*probe, X.ZPixmap, 0xffffffff).data
                t1 = time.perf_counter_ns()
                if len(line) != probe[2] * 4:
                    raise RuntimeError("Expected a 32-bit X11 pixel layout")
                levels = (max(line[:3]), max(line[-4:-1]))
                if levels[side] > 16 and levels[1 - side] == 0:
                    break
                if t1 - t0 > 2_000_000_000:
                    raise TimeoutError(f"{case} sample {i}, pixel levels {levels}")
                time.sleep(args.poll_us / 1_000_000)
            if i >= 6:
                samples.append([args.label, args.run, case, i - 5, len(packet), (t1 - t0) / 1e6])
            time.sleep(gap.uniform(1 / 60, 2 / 60) if gap else 0.025)
        barrier()
    return samples


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--label", required=True)
    parser.add_argument("--output", required=True)
    parser.add_argument("--run", type=int, default=1)
    parser.add_argument("--moves-only", action="store_true", help="skip retransmissions")
    parser.add_argument("--samples", type=int, default=50)
    parser.add_argument("--jitter-seed", type=int, help="vary pauses over a 60 Hz refresh period")
    parser.add_argument("--poll-us", type=int, default=50)
    args = parser.parse_args()
    if min(args.run, args.samples, args.poll_us) < 1:
        parser.error("run, samples and poll interval must be positive")
    conn = display.Display()
    old = termios.tcgetattr(0)
    try:
        tty.setraw(0)
        rows = measure(args, conn)
    finally:
        termios.tcsetattr(0, termios.TCSADRAIN, old)
        write(b"\033[0m\033[?25h\033[?1049l")
        conn.close()
    with open(args.output, "w", newline="", encoding="utf-8") as out:
        writer = csv.writer(out)
        writer.writerow(["label", "run", "case", "sample", "bytes", "ms"])
        writer.writerows(rows)
