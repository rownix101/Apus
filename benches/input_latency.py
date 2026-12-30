"""Measure synthetic X11 key delivery through PTY response and window readback."""
import secrets
import statistics
import subprocess
import sys
import time

from Xlib import X, XK, display, protocol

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


def measure(binary):
    d = display.Display()
    root = d.screen().root
    title = "apus-latency-" + secrets.token_hex(10)
    proc = subprocess.Popen([binary, sys.executable, "-c", CHILD, title])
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

        def send(evt):
            event = evt(time=int(time.monotonic() * 1000) & 0xffffffff,
                        root=root, window=window, child=X.NONE,
                        root_x=0, root_y=0, event_x=0, event_y=0,
                        state=0, detail=code, same_screen=1)
            window.send_event(event, event_mask=0)
            d.flush()

        samples = []
        timeouts = 0
        expected = 255
        for _ in range(62):
            code = d.keysym_to_keycode(XK.XK_F5 if expected else XK.XK_F6)
            start = time.perf_counter()
            send(protocol.event.KeyPress)
            while time.perf_counter() - start < 2:
                pixel = window.get_image(150, 160, 1, 1, X.ZPixmap, 0xffffffff)
                if pixel and pixel.data[:3] == bytes([expected]) * 3:
                    samples.append((time.perf_counter() - start) * 1000)
                    expected = 255 - expected
                    break
                time.sleep(0.0005)
            else:
                if window.get_wm_name() != title:
                    raise RuntimeError("Unexpected PTY input")
                timeouts += 1
            send(protocol.event.KeyRelease)
            if len(samples) == 52 or timeouts >= 5:
                break
            time.sleep(0.025)
        samples = samples[2:]
        if len(samples) != 50:
            raise RuntimeError(f"Only {len(samples)} samples after warmup, {timeouts} timeouts")
        print(f"timeouts={timeouts} n={len(samples)} median={statistics.median(samples):.2f} ms "
              f"p95={statistics.quantiles(samples,n=100)[94]:.2f} ms")
    finally:
        proc.terminate()
        proc.wait()
        d.close()


if __name__ == "__main__":
    measure(sys.argv[1])
