#!/usr/bin/python3
"""Exercise Apus on a private, headless Mutter display with two active PTYs.

Requires Linux, Mutter with xdg-toplevel-drag-v1, dbus-run-session, Python
with PyGObject, and Mesa Vulkan. Use an empty output path on executable
storage. Allow about 4 MiB per round for the protocol trace.

    python3 benches/wayland_soak.py target/release/apus --rounds 32 --out target/soak
    python3 benches/wayland_soak.py --out target/soak  # re-analyze an existing run

The 250 ms samples cover only the Apus process. VRAM/GTT are optional DRM
fdinfo fields. Timings are client-side intervals, including logging overhead.
"""

import argparse
import bisect
import collections
from contextlib import contextmanager
import csv
import json
import os
from pathlib import Path
import re
import signal
import socket
import subprocess
import tempfile
import threading
import time


PRESS = re.compile(r"wl_keyboard[#@]\d+\.key\((\d+), \d+, (\d+), 1\)")


def produce():
    pane = int(os.environ["APUS_PANE"])
    Path(f"pane{pane}").write_text(os.environ["APUS_SOCKET"])
    os.write(1, f"\033]2;SOAK-{pane}\007".encode())
    lines = [
        (f"\033[3{i % 7 + 1}m{pane} {i:05d} abcdefghijklmnopqrstuvwxyz 中文 GPU scroll 1234567890 "
         + ("🌲" if i % 32 == 0 else "") + "\033[0m\n").encode()
        for i in range(1024)
    ]
    blocks = [b"".join(lines[i:i + 64]) for i in range(0, 1024, 64)]
    written = 0
    i = 0
    while not Path("stop").exists():
        written += os.write(1, blocks[i % len(blocks)])
        i += 1
        if i % 256 == 0:
            Path(f"bytes{pane}").write_text(str(written))
        time.sleep(.005)
    Path(f"bytes{pane}").write_text(str(written))


def monitor(app):
    proc = Path(f"/proc/{app.pid}")
    with open("mem.csv", "w", buffering=1) as log:
        rows = csv.writer(log)
        rows.writerow(["epoch", "rss_kib", "vram_kib", "gtt_kib", "fds", "threads", "clients", "bytes"])
        while app.poll() is None:
            try:
                status = (proc / "status").read_text()
                clients = {}
                for fd in (proc / "fdinfo").iterdir():
                    try:
                        info = fd.read_text()
                    except OSError:
                        continue
                    client = re.search(r"drm-client-id:\s+(\d+)", info)
                    if client:
                        clients[client[1]] = dict(re.findall(r"drm-memory-(\w+):\s+(\d+) KiB", info))
                def total(region):
                    values = [int(m[region]) for m in clients.values() if region in m]
                    return sum(values) if values else ""
                rows.writerow([
                    time.time(), re.search(r"VmRSS:\s+(\d+)", status)[1], total("vram"), total("gtt"),
                    len(list((proc / "fd").iterdir())), re.search(r"Threads:\s+(\d+)", status)[1],
                    len(clients), sum(int(f.read_text() or 0) for f in Path(".").glob("bytes*")),
                ])
            except (OSError, TypeError):
                if app.poll() is not None:
                    return
            time.sleep(.25)


def remote_session(app):
    # Connect to the private bus explicitly. Refuse to send input to another compositor.
    from gi.repository import Gio, GLib
    flags = Gio.DBusConnectionFlags
    bus = Gio.DBusConnection.new_for_address_sync(
        Path("bus").read_text().strip(), flags.AUTHENTICATION_CLIENT | flags.MESSAGE_BUS_CONNECTION,
        None, None)
    service = "org.gnome.Mutter.RemoteDesktop"

    owner = bus.call_sync("org.freedesktop.DBus", "/org/freedesktop/DBus",
                          "org.freedesktop.DBus", "GetConnectionUnixProcessID",
                          GLib.Variant("(s)", (service,)), None, Gio.DBusCallFlags.NONE,
                          3000, None).unpack()[0]
    if owner != int(Path("compositor").read_text()):
        raise RuntimeError("Mutter is not the test compositor")

    def call(path, interface, method, args=None):
        return bus.call_sync(service, path, interface, method, args, None,
                             Gio.DBusCallFlags.NONE, 3000, None).unpack()

    path = call("/org/gnome/Mutter/RemoteDesktop", service, "CreateSession")[0]

    def send(name, sig="", *args):
        if app.poll() is not None:
            raise RuntimeError(f"Terminal exited {app.returncode}")
        call(path, service + ".Session", name, GLib.Variant(f"({sig})", args))

    return send


def drive(app, rounds):
    send = remote_session(app)

    def move(x, y):
        send("NotifyPointerMotionRelative", "dd", x, y)
        time.sleep(.04)

    def go(x, y):
        move(-2500, -2500)
        move(x, y)

    def key(*codes):
        for code in codes:
            send("NotifyKeyboardKeycode", "ub", code, True)
        for code in reversed(codes):
            send("NotifyKeyboardKeycode", "ub", code, False)
        time.sleep(.065)

    def drag(dx, dy):
        # Default 1020x702 window centered on the 1600x1000 virtual monitor.
        go(370, 178)
        send("NotifyPointerButton", "ib", 272, True)
        time.sleep(.06)
        move(15, 0)
        move(dx - 15, dy)
        time.sleep(.24)
        send("NotifyPointerButton", "ib", 272, False)
        time.sleep(.38)

    send("Start")
    with open("phases", "w", buffering=1) as log:
        def phase(name):
            print(time.time(), name, file=log)

        time.sleep(.5)
        # The first virtual key can establish wl_keyboard focus on Mutter.
        key(29)
        for i in range(rounds):
            phase(f"scroll-{i}")
            go(600, 420)
            for j in range(80):
                send("NotifyPointerAxisDiscrete", "ui", 0, -1 if j % 40 < 20 else 1)
                time.sleep(.018)
            phase(f"switch-{i}")
            for _ in range(20):
                key(29, 15)
            phase(f"reorder-{i}")
            for _ in range(2):
                drag(275, 0)
            phase(f"detach-{i}")
            for _ in range(6):
                drag(-245, 135)
                key(29, 42, 50)  # Ctrl+Shift+M returns the pane to the original window.
                time.sleep(.15)
            phase(f"settle-{i}")
            time.sleep(1)
        phase("done")
    send("Stop")


def wait_for(path, process):
    for _ in range(250):
        if process.poll() is not None:
            raise RuntimeError(f"process exited {process.returncode} before {path}")
        if path.exists() and path.stat().st_size:
            return
        time.sleep(.04)
    raise TimeoutError(path)


@contextmanager
def private_mutter(*, xwayland=False):
    """Serve a fresh private bus and headless display in the caller's empty directory."""
    with tempfile.TemporaryDirectory(prefix="apus-wl-") as runtime:
        env = os.environ.copy()
        for key in ("DISPLAY", "XAUTHORITY", "WAYLAND_DISPLAY", "WAYLAND_SOCKET", "APUS_BACKEND", "APUS_SOCKET"):
            env.pop(key, None)
        env.update(XDG_RUNTIME_DIR=runtime, XDG_CONFIG_HOME=runtime, GSETTINGS_BACKEND="memory",
                   GTK_A11Y="none")
        # Run only the test compositor on a fresh bus. Capture its address rather
        # than relying on any Mutter service already running on the desktop.
        with open("mutter.log", "w") as log:
            launch = 'echo "$DBUS_SESSION_BUS_ADDRESS" >bus; echo $$ >compositor; exec "$@"'
            command = ["mutter", "--headless", "--virtual-monitor", "1600x1000@60",
                       "--wayland-display", "apus-test"]
            if xwayland:
                # Only Mutter knows the newly allocated X server number and auth file.
                command.extend(["--", "sh", "-c",
                                'echo "$DISPLAY $XAUTHORITY" >xdisplay; exec sleep infinity'])
            else:
                command.append("--no-x11")
            server = subprocess.Popen(["dbus-run-session", "--", "sh", "-c", launch, "bench", *command],
                                      env=env, stderr=log, start_new_session=True)
            try:
                wait_for(Path("bus"), server)
                for _ in range(250):
                    if (Path(runtime) / "apus-test").is_socket():
                        break
                    if server.poll() is not None:
                        raise RuntimeError("Mutter failed, see mutter.log")
                    time.sleep(.04)
                else:
                    raise TimeoutError("Mutter socket")
                env.update(DBUS_SESSION_BUS_ADDRESS=Path("bus").read_text().strip(),
                           WAYLAND_DISPLAY="apus-test", WAYLAND_DEBUG="client")
                if xwayland:
                    wait_for(Path("xdisplay"), server)
                    display, auth = Path("xdisplay").read_text().strip().split(maxsplit=1)
                    if (not re.fullmatch(r":\d+", display) or Path(auth).parent != Path(runtime)
                            or not Path(auth).is_file()):
                        raise RuntimeError("Invalid private XWayland display")
                    env.update(DISPLAY=display, XAUTHORITY=auth, XMODIFIERS="@im=none")
                yield env
            finally:
                if server.poll() is None:
                    os.killpg(server.pid, signal.SIGTERM)
                    server.wait(timeout=5)
                Path("bus").unlink(missing_ok=True)
                if xwayland:
                    Path("xdisplay").unlink(missing_ok=True)


def run(binary, rounds):
    with private_mutter() as env:
        env.update(SHELL=str(Path.cwd() / "producer"), APUS_STATS="1")
        producer = Path("producer")
        producer.write_text(Path(__file__).read_text())
        producer.chmod(0o700)
        with open("trace", "w") as trace:
            app = subprocess.Popen([binary, env["SHELL"]], env=env, stderr=trace)
            sampler = threading.Thread(target=monitor, args=(app,))
            sampler.start()
            try:
                wait_for(Path("pane1"), app)
                with socket.socket(socket.AF_UNIX) as client:
                    client.settimeout(5)
                    client.connect(Path("pane1").read_text())
                    client.sendall(b"1 tab new")
                    client.shutdown(socket.SHUT_WR)
                    if client.recv(128) != b"ok":
                        raise RuntimeError("cannot create second tab")
                wait_for(Path("pane2"), app)
                drive(app, rounds)
            finally:
                Path("stop").touch()
                try:
                    app.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    app.kill()
                    app.wait()
                    raise
                sampler.join()
            if app.returncode:
                raise RuntimeError(f"Apus exited {app.returncode}")


def distribution(samples):
    ordered = sorted(samples)
    return {
        "n": len(samples),
        **{name: round(ordered[int(p * (len(samples) - 1))], 2)
           for name, p in (("p50", .5), ("p95", .95), ("p99", .99), ("max", 1))},
        "over_50ms": sum(x > 50 for x in samples),
    }


def summarize(root):
    """Parse libwayland's HH:MM:SS trace. A buffer attach measures submission, not scanout."""
    phases = [line.split() for line in (root / "phases").read_text().splitlines()]
    times = [float(t) for t, _ in phases]
    if phases[-1][1] != "done":
        raise RuntimeError("incomplete run")
    rounds = sum(name.startswith("settle-") for _, name in phases)
    events = collections.Counter()
    samples = collections.defaultdict(list)
    main_surface = last = preview = None
    inputs = collections.defaultdict(list)
    initial = None
    devices = 0
    serials = set()
    registry = set()
    shm = set()
    stamp = re.compile(r"^\[(\d+):(\d+):([\d.]+)\]")
    with (root / "trace").open(errors="replace") as trace:
        for line in trace:
            if line.startswith("Apus GPU:"):
                devices += 1
            if "new id wl_registry#" in line:
                registry.add(line.split("new id wl_registry#")[1].split(")")[0])
            elif '.bind(' in line and '"wl_shm"' in line:
                shm.add(line.split("#")[-1].split(")")[0])
            elif ".delete_id(" in line:
                key = line.split(".delete_id(")[1].split(")")[0]
                registry.discard(key)
                shm.discard(key)
            if not any(s in line for s in (".attach(", ".axis_discrete(", 'set_title("SOAK-',
                                            "xdg_toplevel#", "start_drag(", ".key(")):
                continue
            match = stamp.match(line)
            if not match:
                continue
            h, m, sec = match.groups()
            clock = int(h) * 3600 + int(m) * 60 + float(sec)
            t = clock + round((times[0] - clock) / 86400) * 86400
            i = bisect.bisect_right(times, t) - 1
            if i >= len(times) - 1:
                continue
            if i >= 0 and initial is None:
                initial = devices, len(registry), len(shm)
            phase = phases[i][1].split("-")[0]
            if "vk display queue" in line and ".attach(wl_buffer" in line:
                surface = line.split("wl_surface#")[1].split(".")[0]
                main_surface = main_surface or surface
                if surface == main_surface:
                    if last is not None and i >= 0:
                        samples[phase].append((t - last) * 1000)
                    for kind, pending in inputs.items():
                        samples[kind].extend((t - start) * 1000 for start in pending)
                        pending.clear()
                    last = t
                elif preview is not None:
                    samples["preview_first_buffer"].append((t - preview) * 1000)
                    preview = None
            elif i >= 0:
                if "xdg_toplevel_drag_v1#" in line and ".attach(" in line:
                    events["detach"] += 1
                    preview = t
                elif ".axis_discrete(" in line:
                    events["wheel"] += 1
                    inputs["wheel_to_next_buffer"].append(t)
                elif (key := PRESS.search(line)) and key[2] == "15" and key[1] not in serials:
                    # winit and the lock-state listener see the same keyboard serial.
                    serials.add(key[1])
                    events["tab_keys"] += 1
                    inputs["tab_to_next_buffer"].append(t)
                elif "start_drag(" in line:
                    events["start_drag"] += 1
                elif "xdg_toplevel#" in line and ".destroy(" in line:
                    events["closed"] += 1
                elif 'set_title("SOAK-' in line and phase in ("switch", "reorder"):
                    events[phase + "_titles"] += 1

    with (root / "mem.csv").open() as log:
        rows = [r for r in csv.DictReader(log) if times[0] <= float(r["epoch"]) < times[-1]]
    settled = [min(rows, key=lambda r: abs(float(r["epoch"]) - float(t) - .55))
               for t, name in phases if name.startswith("settle-")]
    if initial is None or not rows:
        raise RuntimeError("missing Wayland events or memory samples")
    with (root / "settled.csv").open("w") as log:
        out = csv.DictWriter(log, fieldnames=rows[0].keys())
        out.writeheader()
        out.writerows(settled)
    resources = {}
    for field in rows[0]:
        if field == "epoch" or not all(r[field] for r in settled):
            continue
        values = [int(r[field]) for r in settled]
        resources[field] = dict(first_settled=values[0], last_settled=values[-1],
                                peak=max(int(r[field] or 0) for r in rows))
    result = dict(rounds=rounds, seconds=round(times[-1] - times[0], 2), events=events,
                  ms={name: distribution(v) for name, v in samples.items()},
                  resources=resources, extra_devices=devices - initial[0],
                  id_growth=dict(wl_registry=len(registry) - initial[1], wl_shm=len(shm) - initial[2]))
    report = json.dumps(result, indent=2)
    (root / "summary.json").write_text(report + "\n")
    print(report)
    expected = dict(wheel=80, tab_keys=20, reorder_titles=2, start_drag=6, detach=6, closed=6)
    if (any(events[k] != n * rounds for k, n in expected.items())
            or events["switch_titles"] != events["tab_keys"]
            or len(samples["preview_first_buffer"]) != rounds * 6):
        raise RuntimeError(f"incomplete Wayland workload in {rounds} rounds: {dict(events)}")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("binary", type=Path, nargs="?")
    parser.add_argument("--rounds", type=int, default=30)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    if args.binary is None:
        summarize(args.out)
        return
    if not args.binary.is_file():
        parser.error("binary does not exist")
    if args.rounds <= 0:
        parser.error("--rounds must be positive")
    binary = args.binary.resolve()
    args.out.mkdir(mode=0o700, parents=True, exist_ok=False)
    os.chdir(args.out)
    run(binary, args.rounds)
    summarize(Path.cwd())


if __name__ == "__main__":
    if Path(__file__).name == "producer":
        produce()
    else:
        main()
