"""Compare native Wayland PTY throughput with kitty and an optional previous build."""

import argparse
import csv
import os
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile

from pty_throughput import CASES, UNICODE_CASES, MIB, image_cases


def collect(path, label, units, samples):
    expected = {(case, n) for case in units for n in range(1, 7)}
    with path.open(newline="") as f:
        for row in csv.DictReader(f):
            case = row["case"]
            key = case, int(row["round"])
            if (key not in expected or row["label"] != label
                    or (row["columns"], row["rows"]) != ("100", "30")):
                raise ValueError(f"Unexpected sample in {path}: {row}")
            expected.remove(key)
            length = len(units[case])
            if int(row["bytes"]) != 8 * MIB // length * length:
                raise ValueError(f"Unexpected payload size in {path}: {row}")
            samples[case][label].append(float(row["MiB_s"]))
    if expected:
        raise ValueError(f"Missing samples in {path}: {expected}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--apus", type=Path, default=Path("target/release/apus"))
    parser.add_argument("--before", type=Path, help="optional older Apus binary")
    args = parser.parse_args()
    if not os.getenv("WAYLAND_DISPLAY"):
        parser.error("requires a Wayland session")
    terminals = {"apus": [args.apus.resolve()], "kitty": [
        "kitty", "-c", "NONE", "-o", "linux_display_server=wayland",
        "-o", "remember_window_size=no", "-o", "initial_window_width=100c",
        "-o", "initial_window_height=30c", "-o", "scrollback_lines=10000",
    ]}
    if args.before:
        terminals["before"] = [args.before.resolve()]
    Path("target").mkdir(exist_ok=True)
    out = Path(tempfile.mkdtemp(dir="target", prefix="pty-compare.")).resolve()
    print(f"CSV directory: {out}", flush=True)
    config = out / "config"
    config.mkdir()
    env = dict(os.environ, XDG_CONFIG_HOME=str(config))
    for name in ("DISPLAY", "APUS_BACKEND", "APUS_STATS", "APUS_RENDERER", "APUS_PIPELINE"):
        env.pop(name, None)
    script = Path(__file__).resolve().with_name("pty_throughput.py")
    for group, option, units in [
        ("text", [], CASES), ("unicode", ["--unicode-detail"], UNICODE_CASES),
        ("images", ["--images"], image_cases()),
    ]:
        samples = {case: {label: [] for label in terminals} for case in units}
        for run in range(4):
            order = list(terminals)
            if run >= 2 and len(order) > 2:
                order = order[1:] + order[:1]
            if run % 2:
                order.reverse()
            for label in order:
                path = out / f"{group}-{label}-{run + 1}.csv"
                subprocess.run([*terminals[label], sys.executable, script, *option,
                                "--rounds", "6", "--mib", "8", "--label", label,
                                "--output", path], env=env, check=True, timeout=60)
                collect(path, label, units, samples)
        for case, by_label in samples.items():
            values = {label: statistics.median(data) for label, data in by_label.items()}
            print(case, "MiB/s n=24", *(f"{k}={v:.1f}" for k, v in values.items()),
                  f"apus/kitty={values['apus'] / values['kitty']:.2f}x", flush=True)


if __name__ == "__main__":
    main()
