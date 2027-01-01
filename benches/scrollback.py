"""Run inside the terminal on its primary screen. Measure scrollback growth and reuse."""

import argparse
import csv
import os
from pathlib import Path
import termios
import time
import tty

from pty_throughput import barrier, wait_for_grid, write


def memory():
    # The benchmark must be launched as the terminal's direct child.
    time.sleep(0.12)
    lines = Path(f"/proc/{os.getppid()}/smaps_rollup").read_text().splitlines()
    usage = {}
    for line in lines:
        key, _, value = line.partition(":")
        if key in ("Pss", "Anonymous"):
            usage[key] = int(value.split()[0])
    return usage


def measure(text):
    cols, rows = os.get_terminal_size(1)
    if not text.isascii() or (text and not text.isprintable()) or len(text) >= cols:
        raise ValueError("Use printable ASCII shorter than one line")
    line = text.encode() + b"\r\n"
    old = termios.tcgetattr(0)
    samples = []
    try:
        tty.setraw(0)
        write(f"\033[?25l\033[{rows};1H".encode())
        barrier()
        initial = memory()
        total = 0
        for count in [1] * 1001 + [8999, 50000]:
            data = line * count
            start = time.perf_counter_ns()
            write(data)
            barrier()
            elapsed = (time.perf_counter_ns() - start) / 1000
            total += count
            usage = memory() if total in (40, 10000) else {}
            samples.append([
                cols, rows, total, count, elapsed, usage.get("Pss"), usage.get("Anonymous")
            ])
    finally:
        write(b"\033[?25h")
        termios.tcsetattr(0, termios.TCSANOW, old)
    return [[cols, rows, 0, 0, 0, initial["Pss"], initial["Anonymous"]], *samples]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", required=True)
    parser.add_argument("--text", default="", help="short ASCII line to scroll")
    parser.add_argument("--wait-grid", action="store_true", help="wait for the comparison grid of 100x30")
    args = parser.parse_args()
    if args.wait_grid:
        wait_for_grid()
    samples = measure(args.text)
    with open(args.output, "w", newline="") as out:
        writer = csv.writer(out)
        writer.writerow(["columns", "rows", "total", "count", "us", "pss_kib", "anon_kib"])
        writer.writerows(samples)
