"""Run *inside* a terminal. Measure bytes accepted through the final cursor report."""

import argparse
import base64
import csv
import os
import random
import re
import select
import struct
import sys
import termios
import time
import tty
import zlib
from contextlib import nullcontext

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


def image_cases(*, include_alpha_png=False):
    """Repeat a named placement so transfers cannot fill the image store."""
    def stream(fmt, raw):
        data = base64.b64encode(raw)
        packet = bytearray()
        for i in range(0, len(data), 4096):
            header = f"a=T,i=1,p=1,C=1,q=1,f={fmt},s=384,v=256,c=48,r=12," if not i else ""
            more = int(i + 4096 < len(data))
            packet.extend(f"\x1b_G{header}m={more};".encode() + data[i:i + 4096] + b"\x1b\\")
        return bytes(packet)

    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))

    def png(pixels, channels):
        stride = 384 * channels
        lines = b"".join(b"\0" + pixels[i:i + stride] for i in range(0, len(pixels), stride))
        header = struct.pack(">IIBBBBB", 384, 256, 8, 2 if channels == 3 else 6, 0, 0, 0)
        return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
                + chunk(b"IDAT", zlib.compress(lines)) + chunk(b"IEND", b""))

    rng = random.Random(42)
    rgb = rng.randbytes(384 * 256 * 3)
    rgba = rng.randbytes(384 * 256 * 4)
    cases = {"rgb": stream(24, rgb), "rgba": stream(32, rgba), "png": stream(100, png(rgb, 3))}
    if include_alpha_png:
        cases["png_alpha"] = stream(100, png(rgba, 4))
    return cases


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
        if b"\x1b_G" in data:
            raise RuntimeError(f"Unexpected graphics reply: {data!r}")


def wait_for_grid():
    # GTK can start the PTY before the window has its final allocation.
    deadline = time.monotonic() + 3
    while (size := os.get_terminal_size(1)) != (100, 30):
        if time.monotonic() >= deadline:
            raise ValueError(f"Expected 100x30, got {size}")
        time.sleep(.01)


def benchmark(args):
    cols, rows = os.get_terminal_size(1)
    result = []
    units = UNICODE_CASES if args.unicode_detail else CASES
    if args.images:
        units = image_cases()
    payloads = {
        case: unit * (MIB * args.mib // len(unit)) for case, unit in units.items()
    }
    old = termios.tcgetattr(0)
    try:
        tty.setraw(0)
        write(b"\x1b[?1049h\x1b[?25l")
        if args.images:
            write(b"\x1b_Ga=q,i=31,f=24,s=1,v=1;AAAA\x1b\\")
            reply = b""
            deadline = time.monotonic() + 3
            while b"\x1b_Gi=31;OK\x1b\\" not in reply:
                if not select.select([0], [], [], max(0, deadline - time.monotonic()))[0]:
                    raise TimeoutError("No Kitty graphics capability reply")
                reply = reply[-32:] + os.read(0, 512)
        for case, unit in units.items():
            write(unit * max(1, MIB // 4 // len(unit)))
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
    detail = parser.add_mutually_exclusive_group()
    detail.add_argument("--images", action="store_true", help="Kitty RGB, RGBA and PNG streams")
    detail.add_argument("--unicode-detail", action="store_true",
                        help="measure continuous CJK, multilingual lines and emoji separately")
    parser.add_argument("--wait-grid", action="store_true", help="wait for the comparison grid of 100x30")
    args = parser.parse_args()
    if not os.isatty(0) or not os.isatty(1) or min(args.rounds, args.mib) < 1:
        parser.error("Run inside a terminal with positive --rounds and --mib")
    if args.wait_grid:
        wait_for_grid()
    rows = benchmark(args)
    with (open(args.output, "w", encoding="utf-8", newline="") if args.output
          else nullcontext(sys.stdout)) as out:
        writer = csv.writer(out, lineterminator="\n")
        writer.writerow(["label", "columns", "rows", "case", "round", "bytes", "ms", "MiB_s"])
        writer.writerows(rows)
