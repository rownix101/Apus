"""Verify the actual image pixels used by the cross-terminal comparison."""
import csv
import secrets
import sys
import termios
import time
import tty
from pathlib import Path

from image_latency import find_window
from input_latency import calibration_cell
from pty_throughput import barrier, image_cases, wait_for_grid, write
from Xlib import X, display

SIZES = {"native": (384, 256), "scaled": (480, 264)}
TYPES = ("png", "png_alpha")
MOVE = b"\033_Ga=p,i=1,p=1,C=1,q=2,c=48,r=12\033\\"


def capture(label, output):
    wait_for_grid()
    title = "image-test-" + secrets.token_hex(10)
    write(f"\033]2;{title}\007\033[?1049h\033[?25l\033[48;2;0;0;0m\033[2J"
          "\033[6;8H\033[48;2;255;0;0m \033[48;2;0;0;0m".encode())
    d = display.Display()
    window = find_window(d, title)
    time.sleep(.3)
    x, y, w, h = calibration_cell(window)
    if (w, h) != (10, 22):
        raise RuntimeError(f"Unexpected cell size {w}x{h}")
    # Stay clear of rounded GTK window corners. The top-left of the
    # image is column 2, row 3. The two destinations still fit the grid.
    left, top = x - 7 * w, y - 5 * h
    marker = 0

    def frame(command, width, height, *, inset=10):
        # A DSR can arrive while the X11 window still contains the last
        # image. Wait for a fresh marker outside the capture rectangle.
        nonlocal marker
        marker += 30
        write(command + f"\033[25;4H\033[48;2;{marker};0;0m \033[48;2;0;0;0m".encode())
        barrier()
        deadline = time.monotonic() + 3
        while True:
            pixel = window.get_image(left + 3 * w + w // 2, top + 24 * h + h // 2,
                                     1, 1, X.ZPixmap, 0xffffffff).data
            if pixel[:3] == bytes((0, 0, marker)):
                break
            if time.monotonic() >= deadline:
                raise TimeoutError(f"Window did not show frame marker {marker}")
            time.sleep(.01)
        time.sleep(.1)
        data = window.get_image(left + inset, top + 2 * h, width, height, X.ZPixmap, 0xffffffff).data
        if len(data) != 4 * width * height:
            raise ValueError("Unexpected X11 image format")
        rgb = bytearray(3 * width * height)
        for i in range(3):
            rgb[i::3] = data[2-i::4]
        return rgb

    packets = image_cases(include_alpha_png=True)
    counts = {}
    for kind in TYPES:
        for size, (width, height) in SIZES.items():
            packet = packets[kind].replace(b"q=1,", b"q=2,", 1)
            if size == "native":
                packet = packet.replace(b"c=48,r=12,", b"", 1)
            data = frame(b"\033_Ga=d,d=A,q=2\033\\\033[2J\033[3;2H" + packet, width, height)
            counts[f"{kind}-{size}"] = max(data)
            Path(f"{label}-{kind}-{size}.rgb").write_bytes(data)

    # Compare each moved frame against the original pixels on a black grid.
    original = frame(b"\033[3;2H" + packets["rgb"], 480, 264)
    Path(f"{label}-rgb-original.rgb").write_bytes(original)
    counts["rgb"] = max(original)
    for col in (50, 49):
        data = frame(f"\033[3;{col + 2}H".encode() + MOVE, 1000, 264, inset=0)
        Path(f"{label}-move-{col}.rgb").write_bytes(data)
        if bool(max(data)) != bool(counts["rgb"]):
            raise ValueError(f"Image visibility changed on move to {col}")
        expected = bytearray(len(data))
        for row in range(264):
            offset = (1000 * row + (col + 1) * 10) * 3
            expected[offset:offset + 1440] = original[row * 1440:(row + 1) * 1440]
        if counts["rgb"]:
            counts[f"move-{col}"] = max(abs(a - b) for a, b in zip(data, expected, strict=True))
    d.close()
    with output.open("w", newline="") as f:
        csv.writer(f).writerows(counts.items())


def compare(labels, supported):
    with open("pixels.csv", "w", newline="") as f:
        writer = csv.writer(f)
        writer.writerow(["label", "format", "size", "pixels", "max_channel_delta_vs_kitty",
                         "pixels_over_one_level"])
        for label in labels:
            with open(f"pixel-check-{label}.csv", newline="") as check:
                results = {k: int(v) for k, v in csv.reader(check)}
            if bool(results["rgb"]) != (label in supported):
                raise RuntimeError(f"Unexpected RGB support for {label}")
            if label in supported:
                print(label, "max RGB channel change after moving 50 / 1 columns",
                      results["move-50"], results["move-49"], flush=True)
            for kind in TYPES:
                for size, (width, height) in SIZES.items():
                    name = f"{kind}-{size}"
                    if (results[name] > 0) != (label in supported):
                        raise RuntimeError(f"Graphics query and displayed pixels disagree for {label} {name}")
                    if label not in supported or "kitty" not in supported:
                        continue
                    a = Path(f"{label}-{name}.rgb").read_bytes()
                    b = Path(f"kitty-{name}.rgb").read_bytes()
                    if len(a) != width * height * 3 or len(a) != len(b):
                        raise ValueError(f"Invalid pixel count for {label} {name}")
                    delta = bytes(abs(x - y) for x, y in zip(a, b, strict=True))
                    over = sum(max(delta[i:i+3]) > 1 for i in range(0, len(delta), 3))
                    writer.writerow([label, kind, size, width * height, max(delta), over])


if __name__ == "__main__":
    old = termios.tcgetattr(0)
    try:
        tty.setraw(0)
        capture(sys.argv[1], Path(sys.argv[2]))
    finally:
        write(b"\033[0m\033[?25h\033[?1049l")
        termios.tcsetattr(0, termios.TCSANOW, old)
