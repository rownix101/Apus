"""Summarize the render benchmark's CSV, taking medians across rounds."""

import csv
import math
import statistics
import sys
from collections import defaultdict


def summarize(data):
    groups = defaultdict(list)
    for row in csv.DictReader(data):
        groups[row["size"], row["case"], row["mode"]].append(row)
    if not groups:
        raise SystemExit("No samples in CSV")

    metrics = {
        "grid": "grid_p50_us",
        "cpu": "cpu_p50_us",
        "gpu": "gpu_p50_us",
        "wall": "wall_p50_us",
        "p95": "wall_p95_us",
        "mean": "wall_mean_us",
        "bytes": "grid_bytes",
        "writes": "writes",
        "shaded": "shaded_px",
        "copied": "copied_px",
    }
    print(f"{'size':10} {'case':9} {'mode':11}", *(f"{k:>10}" for k in metrics))
    for (size, case, mode), rows in groups.items():
        values = [
            statistics.median(float(row[k]) for row in rows) for k in metrics.values()
        ]
        print(
            f"{size:10} {case:9} {mode:11}",
            *(f"{v:10.1f}" if math.isfinite(v) else f"{'-':>10}" for v in values),
        )


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("Usage: python3 benches/summarize.py results.csv")
    with open(sys.argv[1], newline="", encoding="utf-8") as data:
        summarize(data)
