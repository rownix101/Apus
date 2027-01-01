#!/usr/bin/env bash
# Run from the project root with python-xlib installed in the active Python.
set -euo pipefail
before=
backends=(wayland x11)
options=()
width=1px height=2px
while (($#)); do
    case $1 in
        --before) before=$(realpath "$2"); shift 2 ;;
        --x11-only) backends=(x11); shift ;;
        --moves-only) backends=(x11); options=(--moves-only); shift ;;
        --kitty-cell-adjust) width=$2; height=$3; shift 3 ;;
        *) echo "Usage: $0 [--before BINARY] [--x11-only | --moves-only] [--kitty-cell-adjust WIDTH HEIGHT]" >&2; exit 2 ;;
    esac
done
python3 -c 'import Xlib'
cargo build --release --locked
out=$(mktemp -d "$PWD/target/image-compare.XXXXXX")
echo "CSV directory: $out"
export XDG_CONFIG_HOME="$out/config" PYTHONDONTWRITEBYTECODE=1 XMODIFIERS=@im=none
unset APUS_STATS APUS_RENDERER APUS_PIPELINE APUS_X11_BLIT APUS_UPLOAD
mkdir "$XDG_CONFIG_HOME"
python=$(command -v python3)
order=(apus kitty kitty apus apus kitty kitty apus)
if [[ $before ]]; then
    test -x "$before"
    order=(apus kitty before before kitty apus kitty before apus apus before kitty)
fi
for backend in "${backends[@]}"; do
    declare -A runs=([apus]=0 [kitty]=0 [before]=0)
    for label in "${order[@]}"; do
        i=$((runs[$label]+1))
        runs[$label]=$i
        case $label in
            kitty) term=(kitty -c NONE -o "linux_display_server=$backend" -o remember_window_size=no
                         -o initial_window_width=100c -o initial_window_height=30c -o scrollback_lines=10000
                         -o "modify_font=cell_width $width" -o "modify_font=cell_height $height") ;;
            apus) term=(target/release/apus) ;;
            before) term=("$before") ;;
        esac
        file="$out/$backend-$label-$i.csv"
        echo "$backend $label $i"
        if [[ $backend == wayland ]]; then
            timeout 45 env -u DISPLAY -u APUS_BACKEND "${term[@]}" "$python" \
                "$PWD/benches/pty_throughput.py" --images --label "$label" --output "$file"
        else
            APUS_BACKEND=x11 timeout 45 "${term[@]}" "$python" "$PWD/benches/image_latency.py" \
                --run "$i" --label "$label" --output "$file" "${options[@]}"
        fi
        test -s "$file"
    done
done

"$python" - "$out" "$before" "${options[*]}" "${backends[@]}" <<'PY'
import csv
from pathlib import Path
import statistics
import sys

out, before, moves, *backends = sys.argv[1:]
for backend in backends:
    cases = [] if moves else ["rgb", "rgba", "png"]
    metric, n = "MiB_s", 6
    if backend == "x11":
        metric, n = "ms", 50
        cases.extend(["move", "glide"])
    for label in ["apus", "kitty"] + (["before"] if before else []):
        groups = {case: [] for case in cases}
        for run in range(1, 5):
            path = Path(out) / f"{backend}-{label}-{run}.csv"
            expected = {(case, i) for case in cases for i in range(1, n + 1)}
            with path.open(newline="") as f:
                for row in csv.DictReader(f):
                    if backend == "wayland":
                        valid = (row["columns"], row["rows"]) == ("100", "30")
                        sample = int(row["round"])
                    else:
                        valid = int(row["run"]) == run
                        sample = int(row["sample"])
                    key = row["case"], sample
                    if row["label"] != label or not valid or key not in expected:
                        raise ValueError(f"Unexpected sample in {path}: {row}")
                    expected.remove(key)
                    groups[row["case"]].append(float(row[metric]))
            if expected:
                raise ValueError(f"Missing samples in {path}: {expected}")
        for case, data in groups.items():
            p95 = statistics.quantiles(data, n=100)[94]
            print(f"{label} {case} {metric} n={len(data)} median={statistics.median(data):.3f}"
                  + (f" p95={p95:.3f}" if backend == "x11" else ""))
PY
