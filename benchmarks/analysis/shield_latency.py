#!/usr/bin/env python3
"""Plot shield-latency results for Paper 2 §4.3.

Reads:
    benchmarks/results/shield_latency_synthesis.csv (n, k, reachable, unsafe_pairs, synth_ms)
    benchmarks/results/shield_latency_lookup.csv    (k, reachable, unsafe_pairs, n_lookups, mean_ns, median_ns, p99_ns)

Writes:
    figures/paper2-shielded-rl/figures/shield_latency.pdf
    (Writes to `figures/` at the repository root by default; override with `--out-dir DIR` or `RUS_FIGURES_DIR` (see `_outdir.py`).)

Two-panel figure:
  (left)  Synthesis wall-clock vs grid size n for each k ∈ {1, 3, 5, 7}.
          Log-scale y; the n=4..12 sweep makes the polynomial scaling visible.
  (right) Runtime lookup time: bar chart of median + p99 per k.

The takeaway, repeated verbatim in the paper's caption: synthesis is a
one-shot offline cost (≤ 77 ms at n=12, k=7 on a 2026 laptop); the runtime
`is_safe` lookup is constant-time and runs at tens of nanoseconds — well
inside any robotics control loop.
"""

from __future__ import annotations
import csv
import pathlib
import sys

import matplotlib.pyplot as plt

ROOT = pathlib.Path(__file__).resolve().parents[2]
RESULTS = ROOT / "benchmarks" / "results"
SYNTH = RESULTS / "shield_latency_synthesis.csv"
LOOKUP = RESULTS / "shield_latency_lookup.csv"
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from _outdir import out_dir  # noqa: E402

OUT = out_dir() / "paper2-shielded-rl" / "figures" / "shield_latency.pdf"


def _read(path: pathlib.Path) -> list[dict[str, str]]:
    if not path.exists():
        sys.stderr.write(f"[shield_latency] missing: {path}\n")
        return []
    with path.open() as f:
        return list(csv.DictReader(f))


def main() -> int:
    synth = _read(SYNTH)
    lookup = _read(LOOKUP)
    if not synth or not lookup:
        sys.stderr.write("[shield_latency] no data; run the example first\n")
        return 1

    # Group synthesis by k → series of (n, ms).
    by_k: dict[int, list[tuple[int, float]]] = {}
    for row in synth:
        k = int(row["k"])
        n = int(row["n"])
        ms = float(row["synth_ms"])
        by_k.setdefault(k, []).append((n, ms))
    for k in by_k:
        by_k[k].sort(key=lambda p: p[0])

    fig, (ax_left, ax_right) = plt.subplots(1, 2, figsize=(9.6, 3.4))

    # ----- Left: synthesis time vs n, one line per k -----
    for k in sorted(by_k):
        xs = [n for n, _ in by_k[k]]
        ys = [ms for _, ms in by_k[k]]
        ax_left.plot(xs, ys, marker="o", linewidth=1.4, label=f"k={k}")
    ax_left.set_yscale("log")
    ax_left.set_xlabel("grid size $n$ ($n \\times n$)")
    ax_left.set_ylabel("synthesis wall-clock (ms, log)")
    ax_left.set_title("Shield synthesis time")
    ax_left.grid(True, which="both", alpha=0.25)
    ax_left.legend(fontsize=8, loc="upper left")

    # ----- Right: lookup latency by k -----
    ks_lu = [int(r["k"]) for r in lookup]
    medians = [float(r["median_ns"]) for r in lookup]
    p99s = [float(r["p99_ns"]) for r in lookup]
    x = list(range(len(ks_lu)))
    w = 0.36
    ax_right.bar([xi - w / 2 for xi in x], medians, width=w, label="median",
                 color="#1f77b4")
    ax_right.bar([xi + w / 2 for xi in x], p99s, width=w, label="p99",
                 color="#ff7f0e")
    ax_right.set_xticks(x)
    ax_right.set_xticklabels([f"k={k}" for k in ks_lu])
    ax_right.set_ylabel("per-call lookup (ns)")
    ax_right.set_title(f"Runtime `is_safe` lookup (1e6 calls, n=8)")
    ax_right.grid(True, axis="y", alpha=0.25)
    ax_right.legend(fontsize=8)

    OUT.parent.mkdir(parents=True, exist_ok=True)
    fig.tight_layout()
    fig.savefig(OUT, bbox_inches="tight")
    print(f"[shield_latency] wrote {OUT}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
