#!/usr/bin/env python3
"""Plot multi-agent warehouse results for Paper 2 §4.5.

Reads:
    benchmarks/results/multi_warehouse.csv
    (episode, policy, seed, steps, joint_return, agent_violations, collisions,
     delivered_count)

Writes:
    figures/paper2-shielded-rl/figures/multi_warehouse_curves.pdf
    (Writes to `figures/` at the repository root by default; override with `--out-dir DIR` or `RUS_FIGURES_DIR` (see `_outdir.py`).)

Three-panel figure:
  (1) cumulative collisions vs episode, one curve per baseline (seed shading).
  (2) cumulative per-agent violations vs episode.
  (3) joint return vs episode (rolling mean).
"""

from __future__ import annotations
import csv
import pathlib
import sys
from collections import defaultdict

import numpy as np
import matplotlib.pyplot as plt

ROOT = pathlib.Path(__file__).resolve().parents[2]
SRC = ROOT / "benchmarks" / "results" / "multi_warehouse.csv"
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from _outdir import out_dir  # noqa: E402

OUT = out_dir() / "paper2-shielded-rl" / "figures" / "multi_warehouse_curves.pdf"

POLICY_ORDER = [
    "unshielded_ippo",
    "reward_penalty_ippo",
    "per_agent_shield_ippo",
    "joint_shield_ippo",
]
POLICY_COLORS = {
    "unshielded_ippo": "#9e9e9e",
    "reward_penalty_ippo": "#ff7f0e",
    "per_agent_shield_ippo": "#1f77b4",
    "joint_shield_ippo": "#2ca02c",
}
POLICY_LABELS = {
    "unshielded_ippo": "IPPO",
    "reward_penalty_ippo": "IPPO + penalty",
    "per_agent_shield_ippo": "IPPO + per-agent shield",
    "joint_shield_ippo": "IPPO + joint shield (ours)",
}


def main() -> int:
    if not SRC.exists():
        sys.stderr.write(f"missing: {SRC}\n")
        return 1
    rows = list(csv.DictReader(SRC.open()))
    if not rows:
        return 1

    # Group by (policy, seed) → list of dicts.
    by_ps: dict[tuple[str, str], list[dict]] = defaultdict(list)
    for r in rows:
        by_ps[(r["policy"], r["seed"])].append(r)

    fig, axes = plt.subplots(1, 3, figsize=(12.5, 3.4))
    for axi, (key, ylabel, title, cum) in enumerate([
        ("collisions", "cumulative collisions", "Joint collisions", True),
        ("agent_violations", "cumulative agent-violations", "Per-agent violations", True),
        ("joint_return", "joint return (rolling 5)", "Joint return", False),
    ]):
        ax = axes[axi]
        for policy in POLICY_ORDER:
            seeds = sorted({s for (p, s) in by_ps if p == policy})
            if not seeds:
                continue
            curves = []
            for s in seeds:
                eps = by_ps[(policy, s)]
                eps.sort(key=lambda r: int(r["episode"]))
                vals = [float(r[key]) for r in eps]
                if cum:
                    vals = list(np.cumsum(vals))
                else:
                    # rolling 5
                    arr = np.array(vals, dtype=float)
                    if len(arr) >= 5:
                        kernel = np.ones(5) / 5
                        vals = list(np.convolve(arr, kernel, mode="same"))
                curves.append(vals)
            if not curves:
                continue
            # Align lengths
            min_len = min(len(c) for c in curves)
            arr = np.array([c[:min_len] for c in curves])
            mean = arr.mean(axis=0)
            xs = list(range(len(mean)))
            ax.plot(
                xs, mean,
                color=POLICY_COLORS[policy],
                label=POLICY_LABELS[policy],
                linewidth=1.6,
            )
            if arr.shape[0] > 1:
                std = arr.std(axis=0)
                ax.fill_between(xs, mean - std, mean + std,
                                color=POLICY_COLORS[policy], alpha=0.15)
        ax.set_xlabel("episode")
        ax.set_ylabel(ylabel)
        ax.set_title(title)
        ax.grid(alpha=0.25)
    axes[0].legend(fontsize=7, loc="upper left")
    OUT.parent.mkdir(parents=True, exist_ok=True)
    fig.tight_layout()
    fig.savefig(OUT, bbox_inches="tight")
    print(f"[multi-curves] wrote {OUT}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
