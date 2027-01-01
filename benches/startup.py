"""Measure launch to first Wayland content commit, excluding shell startup."""

import argparse
import os
from pathlib import Path
import re
from statistics import median
import subprocess
import tempfile
import time


def launch(binary, root, *, options=(), environ=None):
    env = dict(os.environ if environ is None else environ,
               XDG_CONFIG_HOME=str(root), WAYLAND_DEBUG="client")
    env.pop("APUS_BACKEND", None)
    surface = None
    attached = False
    elapsed = None
    start = time.perf_counter()
    with subprocess.Popen(
        [binary, *options, "/bin/sleep", "0.1"], env=env, stderr=subprocess.PIPE
    ) as proc:
        for line in proc.stderr:
            if elapsed is not None:
                continue
            if surface is None:
                match = re.search(rb"\.get_xdg_surface\(.*(wl_surface[#@]\d+)", line)
                if match:
                    surface = match[1]
            elif surface + b".attach(wl_buffer" in line:
                attached = True
            elif attached and surface + b".commit()" in line:
                elapsed = (time.perf_counter() - start) * 1000
        if proc.wait() or elapsed is None:
            raise RuntimeError(f"{binary}: missing Wayland frame or failed launch")
    return elapsed


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binaries", nargs="+", type=Path)
    parser.add_argument("--runs", type=int, default=7)
    parser.add_argument("--font", help="installed family to test in 10 themes")
    args = parser.parse_args()
    if not os.getenv("WAYLAND_DISPLAY") or args.runs < 1:
        parser.error("requires a Wayland session and positive run count")
    with tempfile.TemporaryDirectory() as temp:
        for case, count in [("default", 0), ("color", 1), ("font", 10)]:
            if case == "font" and not args.font:
                continue
            root = Path(temp) / case
            folder = root / "apus" / "themes"
            folder.mkdir(parents=True)
            if count:
                (folder.parent / "config.toml").write_text("theme='custom0'")
            for i in range(count):
                font = f"font='{args.font}'\n" if case == "font" else ""
                (folder / f"custom{i}.toml").write_text(
                    font + "[colors]\nbackground='#161421'"
                )
            samples = {path: [] for path in args.binaries}
            for path in samples:
                subprocess.run(
                    [path, "--check-config"],
                    env=dict(os.environ, XDG_CONFIG_HOME=str(root)),
                    stdout=subprocess.DEVNULL,
                    check=True,
                )
                launch(path, root)  # warm up filesystem and driver caches
            for run in range(args.runs):
                for path in reversed(samples) if run % 2 else samples:
                    samples[path].append(launch(path, root))
            for path, values in samples.items():
                print(f"{case} {path} median {median(values):.2f} ms", flush=True)


if __name__ == "__main__":
    main()
