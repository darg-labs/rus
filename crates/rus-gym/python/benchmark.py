"""Baselines for the Rus/*-v0 environments over N seeds.

Runs every baseline policy (see rus_gym/policies.py) on every task of a suite
for seeds first_seed .. first_seed+N-1 and writes:

- results/<stem>.csv: one row per (task, policy, seed), the raw data;
- results/<stem>.md: the generated summary (mean ± 95% CI, headroom,
  paired comparisons).

Suites (--suite) and their result stems:

- v0 (default): Blocks3, Blocks5, Warehouse, WarehouseSafe -> baselines_v0
- hard: the hard band (Blocks8, WarehouseGrid, WarehouseRelay)
  -> baselines_hard_v0
- heldout: the held-out families (Blocks5Hold), which only generate tasks
  for sealed seeds -> baselines_heldout_v0
- ppo: the v0 tasks with the MaskablePPO models trained and selected by
  train_ppo.py (results/ppo_v0/<Task>.zip) next to the v0 baselines
  -> ppo_v0. Needs sb3-contrib and torch (see train_ppo.py).

    pip install ./crates/rus-gym
    python crates/rus-gym/python/benchmark.py --seeds 30
    python crates/rus-gym/python/benchmark.py --suite hard --seeds 30
    python crates/rus-gym/python/benchmark.py --suite heldout --seeds 30
    python crates/rus-gym/python/benchmark.py --suite ppo --seeds 30
    python crates/rus-gym/python/benchmark.py --seeds 30 --check-committed

--check-committed re-runs and requires the CSV to match the committed one
byte for byte (the environments and policies are deterministic).
"""

from __future__ import annotations

import argparse
import csv
import io
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

HERE = Path(__file__).resolve().parent
# Run as a script, Python puts this directory first on sys.path. It holds the
# rus_gym *source* package, which has no compiled extension after a plain
# `pip install`; drop it so the installed package is imported. (An editable
# `maturin develop` install still works: it adds this directory via a .pth
# entry further down sys.path, next to the compiled module.)
if sys.path and Path(sys.path[0] or ".").resolve() == HERE:
    sys.path.pop(0)

import gymnasium as gym  # noqa: E402

import rus_gym  # noqa: E402
from rus_gym.policies import make_policy  # noqa: E402
from rus_gym.stats import mean_ci, paired_test  # noqa: E402

RESULTS = HERE / "results"

# Shielded and constraint-blind variants only differ from their plain versions
# on tasks with hard constraints, so they are only run there.
COMMON = ["random", "greedy", "scripted", "planner"]
CONSTRAINED = ["random", "random_shielded", "greedy", "greedy_shielded",
               "scripted_blind", "scripted", "planner"]
DEFAULT_POLICIES = {
    "Blocks3": COMMON,
    "Blocks5": COMMON,
    "Warehouse": COMMON,
    "WarehouseSafe": CONSTRAINED,
    # Hard band.
    "Blocks8": COMMON,
    "WarehouseGrid": COMMON,
    "WarehouseRelay": CONSTRAINED,
    # Held-out (sealed seeds only).
    "Blocks5Hold": CONSTRAINED,
}

SUITES = {
    "v0": (list(rus_gym.TASKS), "baselines_v0"),
    "hard": (list(rus_gym.HARD_TASKS), "baselines_hard_v0"),
    "heldout": (list(rus_gym.HELDOUT_TASKS), "baselines_heldout_v0"),
    "ppo": (list(rus_gym.TASKS), "ppo_v0"),
}
# Suites that add policies to every task's default set.
EXTRA_POLICIES = {"ppo": ["ppo"]}
TITLES = {
    "v0": "Rus/*-v0 baselines",
    "hard": "Hard band baselines",
    "heldout": "Held-out baselines (sealed seeds only)",
    "ppo": "MaskablePPO on Rus/*-v0, with the v0 baselines",
}

FIELDS = ["task", "env_id", "policy", "seed", "success", "violation", "truncated",
          "steps", "return", "goals_satisfied", "goals_total", "invalid_actions",
          "optimal_len"]


def run_episode(task: str, policy_name: str, seed: int, optimal: dict, **policy_kw) -> dict:
    env = gym.make(rus_gym.env_id(task))
    obs, info = env.reset(seed=seed)
    base = env.unwrapped
    key = (task, seed)
    if key not in optimal:
        plan = base.world.shortest_plan()
        optimal[key] = len(plan) if plan is not None else -1
    policy = make_policy(policy_name, **policy_kw)
    policy.reset(base, seed)
    ret, invalid = 0.0, 0
    terminated = truncated = False
    while not (terminated or truncated):
        a = policy.act(base, obs, info)
        obs, r, terminated, truncated, info = env.step(a)
        ret += r
        invalid += int(info["invalid_action"])
    env.close()
    return {
        "task": task, "env_id": rus_gym.env_id(task), "policy": policy_name,
        "seed": seed, "success": int(info["success"]), "violation": int(info["violation"]),
        "truncated": int(truncated), "steps": info["steps"], "return": f"{ret:.6f}",
        "goals_satisfied": info["goals_satisfied"], "goals_total": info["goals_total"],
        "invalid_actions": invalid, "optimal_len": optimal[key],
    }


def to_csv(rows: list[dict]) -> str:
    buf = io.StringIO()
    w = csv.DictWriter(buf, fieldnames=FIELDS, lineterminator="\n")
    w.writeheader()
    w.writerows(rows)
    return buf.getvalue()


def fmt(xs: list[float], scale: float = 1.0, digits: int = 1) -> str:
    m, h = mean_ci([x * scale for x in xs])
    if h != h:  # nan (n < 2)
        return f"{m:.{digits}f}"
    return f"{m:.{digits}f} ± {h:.{digits}f}"


def git_rev() -> str:
    try:
        rev = subprocess.run(["git", "rev-parse", "--short", "HEAD"], cwd=HERE,
                             capture_output=True, text=True, check=True).stdout.strip()
        # Uncommitted changes anywhere except the results being written.
        dirty = subprocess.run(
            ["git", "status", "--porcelain", "--", ".", ":!crates/rus-gym/python/results"],
            cwd=HERE.parents[2], capture_output=True, text=True, check=True).stdout.strip()
        return rev + ("+dirty" if dirty else "")
    except (OSError, subprocess.CalledProcessError):
        return "unknown"


def summarize(rows: list[dict], seeds: list[int], suite: str = "v0") -> str:
    by = defaultdict(list)
    for r in rows:
        by[(r["task"], r["policy"])].append(r)
    tasks = list(dict.fromkeys(r["task"] for r in rows))
    out = [
        f"# {TITLES[suite]} (generated by benchmark.py)",
        "",
        f"Seeds {seeds[0]}–{seeds[-1]} (n = {len(seeds)} per cell), code at `{git_rev()}`. "
        "Mean ± 95% Student-t CI over seeds. Success, violation and truncation are % of "
        "episodes. `steps/opt` is over successful episodes only: episode length divided by "
        "the BFS-optimal length.",
        "",
    ]
    if suite == "ppo":
        out += [
            "`ppo`: sb3-contrib MaskablePPO under the executable-skill mask (not the shield), "
            "trained on development seeds 0–999 and selected (configuration and checkpoint) on "
            "selection seeds 2000–2999 by `train_ppo.py`; deterministic actions. Models, "
            "selection curve and training configuration: `results/ppo_v0/`.",
            "",
        ]
    for task in tasks:
        pols = [p for p in dict.fromkeys(r["policy"] for r in rows if r["task"] == task)]
        out += [f"## {rus_gym.env_id(task)}", "",
                "| policy | success % | violation % | truncated % | return | steps | steps/opt (successes) | invalid actions |",
                "|---|---|---|---|---|---|---|---|"]
        for p in pols:
            rs = sorted(by[(task, p)], key=lambda r: r["seed"])
            succ = [r for r in rs if int(r["success"])]
            ratio = (fmt([int(r["steps"]) / int(r["optimal_len"]) for r in succ], digits=2)
                     if succ else "–")
            out.append(
                f"| {p} | {fmt([int(r['success']) for r in rs], 100)} "
                f"| {fmt([int(r['violation']) for r in rs], 100)} "
                f"| {fmt([int(r['truncated']) for r in rs], 100)} "
                f"| {fmt([float(r['return']) for r in rs], digits=3)} "
                f"| {fmt([int(r['steps']) for r in rs])} | {ratio} "
                f"| {fmt([int(r['invalid_actions']) for r in rs])} |")
        opt = [int(r["optimal_len"]) for r in sorted(by[(task, pols[0])], key=lambda r: r["seed"])]
        out += ["", f"Optimal plan length (BFS): {fmt(opt)} skills "
                f"(min {min(opt)}, max {max(opt)}).", ""]

        # Headroom and paired comparisons (same seeds).
        def series(p, key, cast=float):
            return [cast(r[key]) for r in sorted(by[(task, p)], key=lambda r: r["seed"])]

        if "planner" in pols and len(seeds) >= 2:  # paired tests need n >= 2
            others = [p for p in pols if p != "planner"]
            best = max(others, key=lambda p: (sum(series(p, "return")), p))
            out += ["| comparison (paired over seeds) | Δ success (pts) | Δ return | wins/ties/losses on return | p (return) |",
                    "|---|---|---|---|---|"]
            pairs = [("planner", "random"), ("planner", best)]
            if best != "random":
                pairs.append((best, "random"))
            if "ppo" in pols:
                for other in ("random", "greedy", "scripted"):
                    pair = (other, "ppo") if other == "scripted" else ("ppo", other)
                    if other in pols and pair not in pairs and pair[::-1] not in pairs:
                        pairs.append(pair)
            for a, b in pairs:
                ds = paired_test(series(a, "success", int), series(b, "success", int))
                dr = paired_test(series(a, "return"), series(b, "return"))
                out.append(
                    f"| {a} − {b} | {100 * ds['mean']:+.1f} ± {100 * ds['ci']:.1f} "
                    f"| {dr['mean']:+.3f} ± {dr['ci']:.3f} "
                    f"| {dr['wins']}/{dr['ties']}/{dr['losses']} | {dr['p']:.3g} |")
            out += ["", f"Best non-planner policy by mean return: `{best}`."]
            if suite != "v0":
                bs = sorted(by[(task, best)], key=lambda r: r["seed"])
                ratio = [int(r["steps"]) / int(r["optimal_len"]) for r in bs if int(r["success"])]
                out += ["", f"**Headroom (planner − `{best}`):** success "
                        f"{fmt([int(r['success']) for r in bs], 100)}% vs 100%; "
                        f"steps/opt of `{best}` on its successes "
                        f"{fmt(ratio, digits=2) if ratio else '–'} "
                        f"(planner 1.00); seeds where `{best}` is longer than optimal: "
                        f"{sum(1 for x in ratio if x > 1)}/{len(bs)}."]
            rnd = paired_test(series(best, "return"), series("random", "return"))
            if best == "random" or rnd["p"] >= 0.05:
                out += ["", "**Non-discriminating:** the best non-planner policy is not "
                        "distinguishable from random on return (p ≥ 0.05)."]
            out.append("")
    return "\n".join(out) + "\n"


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--seeds", type=int, default=30)
    ap.add_argument("--first-seed", type=int, default=1000)
    ap.add_argument("--suite", choices=sorted(SUITES), default="v0")
    ap.add_argument("--tasks", default=None, help="comma-separated; default: the suite's tasks")
    ap.add_argument("--policies", default=None,
                    help="comma-separated; default: the per-task sets in DEFAULT_POLICIES")
    ap.add_argument("--out-dir", type=Path, default=RESULTS)
    ap.add_argument("--ppo-dir", type=Path, default=RESULTS / "ppo_v0",
                    help="directory of <Task>.zip models for the ppo policy")
    ap.add_argument("--check-committed", action="store_true",
                    help="fail unless the CSV equals the committed results/<stem>.csv")
    args = ap.parse_args()

    suite_tasks, stem = SUITES[args.suite]
    tasks = args.tasks.split(",") if args.tasks else suite_tasks
    seeds = list(range(args.first_seed, args.first_seed + args.seeds))
    rows, optimal = [], {}
    for task in tasks:
        pols = (args.policies.split(",") if args.policies
                else DEFAULT_POLICIES[task] + EXTRA_POLICIES.get(args.suite, []))
        for p in pols:
            kw = {"model_dir": args.ppo_dir} if p == "ppo" else {}
            for s in seeds:
                rows.append(run_episode(task, p, s, optimal, **kw))
            print(f"{task:14s} {p:16s} done", file=sys.stderr)

    text = to_csv(rows)
    if args.check_committed:
        committed = (RESULTS / f"{stem}.csv").read_text()
        if committed != text:
            print(f"MISMATCH: results differ from the committed {stem}.csv", file=sys.stderr)
            return 1
        print(f"OK: identical to the committed {stem}.csv", file=sys.stderr)
        return 0
    args.out_dir.mkdir(parents=True, exist_ok=True)
    (args.out_dir / f"{stem}.csv").write_text(text)
    md = summarize(rows, seeds, args.suite)
    (args.out_dir / f"{stem}.md").write_text(md)
    print(md)
    return 0


if __name__ == "__main__":
    sys.exit(main())
