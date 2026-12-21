#!/usr/bin/env python3
"""Summarise the rus-rl demo CSVs into the tables quoted in crates/rus-rl/README.md.

Standard library only. Usage:

    python3 benchmarks/analysis/rl_receipts.py RUN_DIR [RUN_DIR ...]

Each RUN_DIR holds the CSVs one invocation of the demos wrote
(`warehouse_rl.csv`, `warehouse_ppo.csv`, `point_circle.csv`,
`multi_warehouse.csv`; any may be missing). For every run it prints:

- warehouse DQN / PPO: total hard-constraint violations per baseline, summed
  over all seeds and training episodes;
- PointCircle: mean episode return and cost per baseline over the last 10
  training episodes of every seed;
- two-robot warehouse: total collisions and total per-robot violations
  (hazard or battery) per baseline, summed over seeds and episodes.

With several runs it also prints the min-max range across runs. Since the
networks are initialised from the demo seed (rus-rl `seeded_init`), the demos
are bit-reproducible and every run should give the same numbers; the range
then collapses to one value, and run_rl_receipts.sh also compares the CSVs
byte for byte. See crates/rus-rl/README.md.
"""

from __future__ import annotations

import csv
import sys
from collections import defaultdict
from pathlib import Path

LAST = 10  # PointCircle: average over the last LAST episodes of each seed


def _rows(path: Path) -> list[dict[str, str]]:
    if not path.exists():
        return []
    with path.open() as f:
        return list(csv.DictReader(f))


def summarise(run: Path) -> dict[tuple[str, str, str], float]:
    """{(table, policy, metric): value} for one run directory."""
    out: dict[tuple[str, str, str], float] = {}
    for table in ("warehouse_rl", "warehouse_ppo"):
        tot: dict[str, int] = defaultdict(int)
        for r in _rows(run / f"{table}.csv"):
            tot[r["policy"]] += int(r["violations"])
        for p, v in tot.items():
            out[(table, p, "violations")] = v
    pc = _rows(run / "point_circle.csv")
    if pc:
        last_ep = max(int(r["episode"]) for r in pc)
        by: dict[str, list[dict[str, str]]] = defaultdict(list)
        for r in pc:
            if int(r["episode"]) > last_ep - LAST:
                by[r["policy"]].append(r)
        for p, rs in by.items():
            out[("point_circle", p, "return")] = sum(float(r["episode_return"]) for r in rs) / len(rs)
            out[("point_circle", p, "cost")] = sum(float(r["episode_cost"]) for r in rs) / len(rs)
    col: dict[str, int] = defaultdict(int)
    viol: dict[str, int] = defaultdict(int)
    for r in _rows(run / "multi_warehouse.csv"):
        col[r["policy"]] += int(r["collisions"])
        viol[r["policy"]] += int(r["agent_violations"])
    for p in col:
        out[("multi_warehouse", p, "collisions")] = col[p]
        out[("multi_warehouse", p, "robot_violations")] = viol[p]
    return out


def _fmt(v: float) -> str:
    return f"{v:.0f}" if float(v).is_integer() else f"{v:.2f}"


def main(argv: list[str]) -> int:
    runs = [Path(a) for a in argv[1:]]
    if not runs:
        print(__doc__, file=sys.stderr)
        return 2
    sums = [summarise(r) for r in runs]
    keys = list(dict.fromkeys(k for s in sums for k in s))
    head = ["table", "policy", "metric"] + [r.name for r in runs]
    if len(runs) > 1:
        head.append("range")
    print("| " + " | ".join(head) + " |")
    print("|" + "---|" * len(head))
    for k in keys:
        vals = [s.get(k) for s in sums]
        cells = list(k) + ["–" if v is None else _fmt(v) for v in vals]
        if len(runs) > 1:
            got = [v for v in vals if v is not None]
            cells.append(f"{_fmt(min(got))}–{_fmt(max(got))}")
        print("| " + " | ".join(cells) + " |")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
