"""Run *inside* a terminal. Measure bytes accepted through the final cursor report."""

import argparse
import csv
import os
import re
import select
import sys
import termios
import time
import tty


CASES = {
    "ascii": b"0123456789abcdef " * 4 + b"\r\n",
    "unicode": ("GPU 终端日志 任务完成 ✓ " * 3 + "\r\n").encode(),
    "csi": b"\r\x1b[2K\x1b[1;34mstatus\x1b[0m \x1b[38;2;0;190;120mOK\x1b[0m\x1b[3C42%",
}
UNICODE_CASES = {
    "cjk_wrap": ("终端持续输出日志任务完成" * 9).encode(),
    "multilingual": ("Καλημέρα Привет café こんにちは 안녕하세요 " * 2 + "\r\n").encode(),
    "emoji": ("👩‍💻 👍🏽 🇨🇳 ❤️ 1️⃣ " * 3 + "\r\n").encode(),
}
MIB = 1024 * 1024


def write(data):
    view = memoryview(data)
    while view:
        view = view[os.write(1, view):]


def barrier():
    # A device status report proves that the parser reached the end of our
    # stream. It cannot tell us when the compositor displayed those changes.
    write(b"\x1b[6n")
    end = time.monotonic() + 10
    data = b""
    while not re.search(rb"\x1b\[\d+;\d+R", data):
        if not select.select([0], [], [], max(0, end - time.monotonic()))[0]:
            raise TimeoutError("No CSI 6n cursor position reply")
        chunk = os.read(0, 512)
        if not chunk or b"\x03" in chunk:
            raise KeyboardInterrupt
        data = data[-32:] + chunk


def benchmark(args):
    cols, rows = os.get_terminal_size(1)
    result = []
    units = UNICODE_CASES if args.unicode_detail else CASES
    payloads = {
        case: unit * (MIB * args.mib // len(unit)) for case, unit in units.items()
    }
    old = termios.tcgetattr(0)
    try:
        tty.setraw(0)
        write(b"\x1b[?1049h\x1b[?25l")
        for case, unit in units.items():
            write(unit * (MIB // 4 // len(unit)))
            barrier()
        cases = list(units)
        for n in range(1, args.rounds + 1):
            for case in cases:
                payload = payloads[case]
                write(b"\x1b[0m\x1b[H\x1b[2J")
                barrier()
                start = time.perf_counter()
                write(payload)
                barrier()
                elapsed = time.perf_counter() - start
                result.append([
                    args.label, cols, rows, case, n, len(payload),
                    f"{elapsed * 1000:.3f}", f"{len(payload) / MIB / elapsed:.3f}",
                ])
            cases = cases[1:] + cases[:1]
    finally:
        try:
            write(b"\x1b[0m\x1b[?25h\x1b[?1049l")
        finally:
            termios.tcsetattr(0, termios.TCSADRAIN, old)
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--rounds", type=int, default=6)
    parser.add_argument("--mib", type=int, default=8)
    parser.add_argument("--label", default="apus")
    parser.add_argument("--output", help="write CSV here instead of printing it")
    parser.add_argument("--unicode-detail", action="store_true",
                        help="measure continuous CJK, multilingual lines and emoji separately")
    args = parser.parse_args()
    if not os.isatty(0) or not os.isatty(1) or min(args.rounds, args.mib) < 1:
        parser.error("Run inside a terminal with positive --rounds and --mib")
    rows = benchmark(args)
    out = open(args.output, "w", encoding="utf-8", newline="") if args.output else sys.stdout
    writer = csv.writer(out, lineterminator="\n")
    writer.writerow(["label", "columns", "rows", "case", "round", "bytes", "ms", "MiB_s"])
    writer.writerows(rows)
    if args.output:
        out.close()
