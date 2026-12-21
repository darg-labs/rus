#!/usr/bin/env python3
"""Aggregate rus-bench JSONL results into LaTeX tables + figures for the paper.

Usage:
    .venv-bench/bin/python benchmarks/analysis/aggregate.py [results.jsonl ...]

Reads one or more JSONL result files (defaults to benchmarks/results/*.jsonl),
and writes:
  - <out>/tables/main_results.tex   valid/goals/constraint rates by baseline x domain x model
  - <out>/figures/small_model_rescue.pdf   B0 vs B4 valid-rate by model

<out> is `figures/` at the repository root by default; override with
`--out-dir DIR` or `RUS_FIGURES_DIR` (see `_outdir.py`).

Every artefact is tagged with the git commit, the models present, and the clingo
version, so figures/tables are reproducible.
"""
import glob
import json
import subprocess
import sys
from datetime import datetime, timezone
from pathlib import Path

import pandas as pd
import matplotlib
matplotlib.use("Agg")
import matplotlib.pyplot as plt

RUS_ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(Path(__file__).resolve().parent))
from _outdir import out_dir  # noqa: E402

PAPER_DIR = out_dir() / "paper1-planning"

# Baseline display order + pretty names.
ORDER = ["B0_llm_direct", "B2_single_shot", "B3_generic", "B4_ground", "B5_oracle"]
PRETTY = {
    "B0_llm_direct": "B0 LLM-direct",
    "B2_single_shot": "B2 LLM+ASP single-shot",
    "B3_generic": "B3 LLM+ASP generic re-prompt (SOTA)",
    "B4_ground": "B4 GROUND (ours)",
    "B5_oracle": "B5 oracle",
}


def load(paths):
    rows = []
    for p in paths:
        with open(p) as f:
            for line in f:
                line = line.strip()
                if line:
                    rows.append(json.loads(line))
    if not rows:
        sys.exit("no result rows found")
    return pd.DataFrame(rows)


def provenance():
    try:
        commit = subprocess.check_output(
            ["git", "-C", str(RUS_ROOT), "rev-parse", "--short", "HEAD"],
            text=True,
        ).strip()
    except Exception:
        commit = "unknown"
    try:
        clingo = subprocess.check_output(
            [str(RUS_ROOT / "tools" / "clingo"), "--version"], text=True
        ).splitlines()[0]
    except Exception:
        clingo = "unknown"
    ts = datetime.now(timezone.utc).isoformat(timespec="seconds")
    return commit, clingo, ts


def order_key(b):
    return ORDER.index(b) if b in ORDER else 99


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("-")]
    paths = args or sorted(glob.glob(str(RUS_ROOT / "benchmarks" / "results" / "*.jsonl")))
    if not paths:
        sys.exit("no JSONL files; pass paths or populate benchmarks/results/")
    df = load(paths)
    commit, clingo, ts = provenance()

    # Exclude infrastructure failures (HTTP 5xx, rate limits, network) from
    # capability metrics — they are not planning failures. Classify from notes
    # so older runs (without the error_class field) are cleaned too.
    infra_markers = ["http 5", "500", "502", "503", "504", "rate limit", "timeout",
                     "internal server", "error sending request", "connection", "dns", "tls"]

    def is_infra(row):
        if row.get("produced_plan") or row.get("outcome") == "oracle_solved":
            return False
        if str(row.get("error_class", "")) == "infra":
            return True
        note = str(row.get("notes", "")).lower()
        return any(m in note for m in infra_markers)

    mask_infra = df.apply(is_infra, axis=1)
    n_infra = int(mask_infra.sum())
    if n_infra:
        print(f"excluding {n_infra} infrastructure-error rows (HTTP 5xx / rate-limit / network)")
    df = df[~mask_infra].copy()
    if df.empty:
        sys.exit("all rows were infrastructure errors; re-run data collection")

    (PAPER_DIR / "tables").mkdir(parents=True, exist_ok=True)
    (PAPER_DIR / "figures").mkdir(parents=True, exist_ok=True)

    # ---- aggregate ----
    grp = (
        df.groupby(["baseline", "domain", "model"])
        .agg(
            n=("valid", "size"),
            valid=("valid", "mean"),
            goals=("goals_achieved", "mean"),
            cons=("constraints_satisfied", "mean"),
            llm=("llm_calls", "mean"),
            reps=("repair_iterations", "mean"),
            ms=("total_ms", "mean"),
        )
        .reset_index()
    )
    grp["__o"] = grp["baseline"].map(order_key)
    grp = grp.sort_values(["domain", "model", "__o"]).drop(columns="__o")

    # ---- LaTeX table ----
    lines = [
        f"% generated {ts}  commit={commit}  {clingo}",
        f"% sources: {', '.join(Path(p).name for p in paths)}",
        "\\begin{table}[t]",
        "  \\centering",
        "  \\caption{Plan validity by baseline. Valid = executable $\\wedge$ goals $\\wedge$ "
        "hard constraints, scored against the gold problem.}",
        "  \\label{tab:main}",
        "  \\small",
        "  \\begin{tabular}{lllrrrrr}",
        "    \\toprule",
        "    domain & model & baseline & $n$ & valid & goals & cons & LLM \\\\",
        "    \\midrule",
    ]
    for _, r in grp.iterrows():
        lines.append(
            "    {dom} & {model} & {bl} & {n} & {v:.0f}\\% & {g:.0f}\\% & {c:.0f}\\% & {llm:.1f} \\\\".format(
                dom=r["domain"].replace("_", "\\_"),
                model=r["model"].replace("_", "\\_"),
                bl=PRETTY.get(r["baseline"], r["baseline"]).replace("_", "\\_"),
                n=int(r["n"]),
                v=100 * r["valid"],
                g=100 * r["goals"],
                c=100 * r["cons"],
                llm=r["llm"],
            )
        )
    lines += ["    \\bottomrule", "  \\end{tabular}", "\\end{table}", ""]
    out_tab = PAPER_DIR / "tables" / "main_results.tex"
    out_tab.write_text("\n".join(lines))
    print(f"wrote {out_tab}")

    # ---- rescue figure: grouped bars for B0/B3/B4 by model.
    # Shows both stories at once: (a) solver-grounding lifts weak models (B0 -> B4),
    # and (b) GROUND's targeted repair vs the generic-reprompt SOTA (B3 vs B4).
    cols = ["B0_llm_direct", "B3_generic", "B4_ground"]
    fig_src = df[df["baseline"].isin(cols)]
    # Drop models with no usable LLM-baseline data (e.g. cloud-throttled cells).
    valid_models = (
        fig_src.groupby("model")["produced_plan"].any().loc[lambda s: s].index.tolist()
    )
    fig_src = fig_src[fig_src["model"].isin(valid_models)]
    if not fig_src.empty:
        piv = (
            fig_src.groupby(["model", "baseline"])["valid"].mean().unstack("baseline") * 100
        ).reindex(columns=cols).fillna(0.0)
        # Stable model order: gemma small-to-large, then gpt-oss small-to-large.
        order = ["gemma3:4b", "gemma3:12b", "gemma3:27b", "gpt-oss:20b", "gpt-oss:120b"]
        piv = piv.reindex([m for m in order if m in piv.index])
        ax = piv.plot(kind="bar", figsize=(7.5, 3.8),
                      color=["#b0b0b0", "#fdae61", "#2c7fb8"], edgecolor="black", width=0.8)
        ax.set_ylabel("valid-plan rate (%)")
        ax.set_xlabel("model")
        ax.set_ylim(0, 105)
        ax.legend(
            ["B0 LLM-direct", "B3 generic re-prompt (SOTA)", "B4 GROUND (ours)"],
            loc="lower right",
            framealpha=0.95,
        )
        ax.set_title("Plan validity by baseline and model (avg. over tasks)")
        for c in ax.containers:
            ax.bar_label(c, fmt="%.0f", padding=2, fontsize=8)
        plt.xticks(rotation=15, ha="right")
        plt.tight_layout()
        fig_path = PAPER_DIR / "figures" / "small_model_rescue.pdf"
        plt.savefig(fig_path)
        print(f"wrote {fig_path}")

    # ---- console summary ----
    print("\n=== aggregate (valid%) ===")
    with pd.option_context("display.max_rows", None, "display.width", 140):
        show = grp.copy()
        for c in ["valid", "goals", "cons"]:
            show[c] = (100 * show[c]).round(0)
        print(show.to_string(index=False))


if __name__ == "__main__":
    main()
