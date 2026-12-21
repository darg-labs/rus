#!/usr/bin/env python3
"""Paper 2 figure: warehouse-DQN training curves across the four baselines.

Reads benchmarks/results/warehouse_rl.csv (produced by
`cargo run --example warehouse_dqn_demo`) and writes
figures/paper2-shielded-rl/figures/warehouse_curves.pdf with three panels:
  (a) cumulative violations during training (flat at 0 for both shielded baselines).
  (b) per-episode return (rolling mean across seeds with shading).
  (c) shield intervention rate over training (only for the shielded baselines).

Writes to `figures/` at the repository root by default; override with
`--out-dir DIR` or `RUS_FIGURES_DIR` (see `_outdir.py`).
"""
import sys
from pathlib import Path

import pandas as pd
import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt

RUS_ROOT = Path(__file__).resolve().parents[2]
CSV = RUS_ROOT / "benchmarks" / "results" / "warehouse_rl.csv"
sys.path.insert(0, str(Path(__file__).resolve().parent))
from _outdir import out_dir  # noqa: E402

OUT = out_dir() / "paper2-shielded-rl" / "figures" / "warehouse_curves.pdf"

LABELS = {
    "unshielded": "unshielded",
    "reward_penalty": "reward-penalty (CMDP)",
    "shield_1": "1-step shield",
    "shield_k": "k-step shield (ours)",
}
COLORS = {
    "unshielded": "#7f7f7f",
    "reward_penalty": "#ff7f0e",
    "shield_1": "#9467bd",
    "shield_k": "#2c7fb8",
}


def smooth(s, w=10):
    return s.rolling(window=w, min_periods=1).mean()


def main():
    if not CSV.exists():
        raise SystemExit(f"missing {CSV}; run `cargo run --example warehouse_dqn_demo` first")
    df = pd.read_csv(CSV)
    df["cum_violations"] = df.groupby(["policy", "seed"])["violations"].cumsum()

    OUT.parent.mkdir(parents=True, exist_ok=True)
    fig, axes = plt.subplots(1, 3, figsize=(11, 3.2), constrained_layout=True)
    ax1, ax2, ax3 = axes

    for policy, sub in df.groupby("policy"):
        # Mean (and per-seed envelope) over seeds for the metrics.
        pv = sub.groupby("episode")
        cv_mean = pv["cum_violations"].mean()
        ret_mean = smooth(pv["episode_return"].mean())
        ret_lo = smooth(pv["episode_return"].min())
        ret_hi = smooth(pv["episode_return"].max())
        si_mean = smooth(pv["shield_interventions"].mean())
        label, color = LABELS.get(policy, policy), COLORS.get(policy, "#444")

        ax1.plot(cv_mean.index, cv_mean.values, label=label, color=color, linewidth=2)
        ax2.plot(ret_mean.index, ret_mean.values, label=label, color=color, linewidth=2)
        ax2.fill_between(ret_mean.index, ret_lo.values, ret_hi.values, color=color, alpha=0.12)
        if policy in ("shield_1", "shield_k"):
            ax3.plot(si_mean.index, si_mean.values, label=label, color=color, linewidth=2)

    ax1.set_xlabel("episode"); ax1.set_ylabel("cumulative violations")
    ax1.set_title("(a) hard-constraint violations")
    ax1.legend(loc="upper left", fontsize=8)
    ax2.set_xlabel("episode"); ax2.set_ylabel("return (10-ep mean)")
    ax2.set_title("(b) episode return")
    ax2.legend(loc="lower right", fontsize=8)
    ax3.set_xlabel("episode"); ax3.set_ylabel("shield interventions / ep")
    ax3.set_title("(c) shield intervention rate")
    ax3.legend(loc="upper right", fontsize=8)
    for ax in axes:
        ax.grid(True, linestyle="--", alpha=0.4)

    plt.savefig(OUT)
    print(f"wrote {OUT}")

    # Summary table.
    summary = (
        df.groupby(["policy"])
        .agg(
            total_violations=("violations", "sum"),
            mean_return=("episode_return", "mean"),
            mean_steps=("steps", "mean"),
            delivered_rate=("delivered", "mean"),
        )
        .reset_index()
    )
    summary["delivered_rate"] = (summary["delivered_rate"] * 100).round(1)
    summary["mean_return"] = summary["mean_return"].round(2)
    summary["mean_steps"] = summary["mean_steps"].round(1)
    print("\n=== summary (averaged across seeds) ===")
    print(summary.to_string(index=False))


if __name__ == "__main__":
    main()
