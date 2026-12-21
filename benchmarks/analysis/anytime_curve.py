#!/usr/bin/env python3
"""Anytime quality-vs-deadline figure for Paper 1.

Reads JSONL result file(s) (each row tagged with `deadline_secs` from rus-bench)
and plots valid-plan rate as a function of the solver's anytime deadline. Run a
sweep with:

    cargo run -p rus-bench -- --baselines B4 --deadline 1   --out benchmarks/results/anytime_d01.jsonl
    cargo run -p rus-bench -- --baselines B4 --deadline 2   --out benchmarks/results/anytime_d02.jsonl
    cargo run -p rus-bench -- --baselines B4 --deadline 5   --out benchmarks/results/anytime_d05.jsonl
    cargo run -p rus-bench -- --baselines B4 --deadline 10  --out benchmarks/results/anytime_d10.jsonl
    cargo run -p rus-bench -- --baselines B4 --deadline 20  --out benchmarks/results/anytime_d20.jsonl
    cargo run -p rus-bench -- --baselines B4 --deadline 30  --out benchmarks/results/anytime_d30.jsonl

Then:

    .venv-bench/bin/python benchmarks/analysis/anytime_curve.py benchmarks/results/anytime_*.jsonl
"""
import glob
import json
import sys
from pathlib import Path

import pandas as pd
import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt

RUS_ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(Path(__file__).resolve().parent))
from _outdir import out_dir  # noqa: E402

OUT = out_dir() / "paper1-planning" / "figures" / "anytime_curve.pdf"

INFRA_MARKERS = ["http 5", "500", "502", "503", "504", "rate limit", "timeout",
                 "internal server", "error sending request", "connection", "dns", "tls"]


def is_infra(row):
    if row.get("produced_plan") or row.get("outcome") == "oracle_solved":
        return False
    note = str(row.get("notes", "")).lower()
    return any(m in note for m in INFRA_MARKERS)


def main():
    paths = sys.argv[1:] or sorted(glob.glob(str(RUS_ROOT / "benchmarks" / "results" / "anytime_*.jsonl")))
    if not paths:
        sys.exit("no anytime_*.jsonl files; run the deadline sweep first")
    rows = []
    for p in paths:
        with open(p) as f:
            rows.extend(json.loads(l) for l in f if l.strip())
    df = pd.DataFrame(rows)
    df = df[~df.apply(is_infra, axis=1)].copy()
    if "deadline_secs" not in df.columns:
        sys.exit("rows are missing `deadline_secs`; re-run with the updated rus-bench")

    # Plot validity vs deadline per baseline (overlay if multiple baselines present).
    OUT.parent.mkdir(parents=True, exist_ok=True)
    fig, ax = plt.subplots(figsize=(6, 3.8), constrained_layout=True)
    for baseline, sub in df.groupby("baseline"):
        agg = sub.groupby("deadline_secs")["valid"].mean().sort_index() * 100
        ax.plot(agg.index, agg.values, marker="o", linewidth=2, label=baseline)
    ax.set_xlabel("anytime deadline (s)")
    ax.set_ylabel("valid-plan rate (%)")
    ax.set_ylim(0, 105)
    ax.grid(True, linestyle="--", alpha=0.4)
    ax.legend(loc="lower right")
    ax.set_title("GROUND validity vs.\\ solver deadline (anytime)")
    plt.savefig(OUT)
    print(f"wrote {OUT}")

    print("\nsummary (mean valid% by baseline x deadline):")
    print(df.groupby(["baseline", "deadline_secs"])["valid"].mean().mul(100).round(1))


if __name__ == "__main__":
    main()
