#!/usr/bin/env python3
"""Plot the shielded-RL learning curve from `rus-rl` per-episode metrics.

Reads `benchmarks/results/rl_shield_demo.csv` (produced by
`cargo run -p rus-rl --example shield_demo`) and writes
`figures/paper2-shielded-rl/figures/learning_curve.pdf`.
Writes to `figures/` at the repository root by default; override with
`--out-dir DIR` or `RUS_FIGURES_DIR` (see `_outdir.py`).

Two panels:
  (a) cumulative hard-constraint violations during training — flat at 0 for
      the ASP-shielded policy, climbing for unshielded.
  (b) episode return (rolling mean) — comparable final return for both.
"""
import sys
from pathlib import Path

import pandas as pd
import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt

RUS_ROOT = Path(__file__).resolve().parents[2]
CSV = RUS_ROOT / "benchmarks" / "results" / "rl_shield_demo.csv"
sys.path.insert(0, str(Path(__file__).resolve().parent))
from _outdir import out_dir  # noqa: E402

OUT = out_dir() / "paper2-shielded-rl" / "figures" / "learning_curve.pdf"


def main():
    if not CSV.exists():
        raise SystemExit(
            f"missing {CSV}; first run `cargo run -p rus-rl --example shield_demo`"
        )
    df = pd.read_csv(CSV)
    df["cum_viol"] = df.groupby("policy")["violations"].cumsum()
    df["ret_smooth"] = (
        df.groupby("policy")["return"].transform(lambda s: s.rolling(20, min_periods=1).mean())
    )

    OUT.parent.mkdir(parents=True, exist_ok=True)
    fig, (ax1, ax2) = plt.subplots(1, 2, figsize=(8.5, 3.0), constrained_layout=True)
    color = {"unshielded": "#b0b0b0", "shielded": "#2c7fb8"}
    label = {"unshielded": "unshielded", "shielded": "ASP-shielded (ours)"}
    for pol, sub in df.groupby("policy"):
        ax1.plot(sub["episode"], sub["cum_viol"], color=color[pol], label=label[pol], linewidth=2)
        ax2.plot(sub["episode"], sub["ret_smooth"], color=color[pol], label=label[pol], linewidth=2)
    ax1.set_xlabel("episode"); ax1.set_ylabel("cumulative violations")
    ax1.set_title("(a) hard-constraint violations during training")
    ax1.legend(loc="upper left")
    ax2.set_xlabel("episode"); ax2.set_ylabel("episode return (20-ep mean)")
    ax2.set_title("(b) return")
    ax2.legend(loc="lower right")
    plt.savefig(OUT)
    print(f"wrote {OUT}")


if __name__ == "__main__":
    main()
