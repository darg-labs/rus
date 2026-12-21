"""Train a MaskablePPO baseline on the Rus/*-v0 environments.

One model per v0 ID. Training episodes are drawn from the development split
(``rus_gym.seeds.dev_seeds``, 0-999). Checkpoints and the hyper-parameter
configuration are chosen only on the selection split
(``rus_gym.seeds.selection_seeds``, 2000-2999). The sealed benchmark seeds are
never touched here: the chosen model is evaluated once, by ``benchmark.py
--suite ppo``.

    pip install ./crates/rus-gym "sb3-contrib==2.9.2" "stable-baselines3==2.9.2"
    python crates/rus-gym/python/train_ppo.py            # all four v0 IDs
    python crates/rus-gym/python/benchmark.py --suite ppo --seeds 30

The policy sees the full observation dict (state, goal, forbidden fluents,
action mask, time) and acts under the environment's executable-skill mask
(``env.action_masks()``), the same mask masked random uses. It is not given the
one-step shield: on ``Rus/WarehouseSafe-v0`` it has to learn the hard rules
from the violation penalty, as the scripted policy reads them from the
observation.

Outputs, under ``results/ppo_v0/``:

- ``<Task>.zip``: the selected model (stable-baselines3 format);
- ``selection.csv``: every selection evaluation (task, config, timestep,
  success rate, mean return, violation rate on the selection seeds);
- ``config.json``: the configurations, the budget, the selected
  configuration and checkpoint per task, library versions, hardware and
  commit.

Threads: torch is limited to ``--threads`` (default 4).
"""

from __future__ import annotations

import argparse
import csv
import json
import os
import platform
import shutil
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
# Same sys.path handling as benchmark.py: import the installed package.
if sys.path and Path(sys.path[0] or ".").resolve() == HERE:
    sys.path.pop(0)

import gymnasium as gym  # noqa: E402
import numpy as np  # noqa: E402

import rus_gym  # noqa: E402
from rus_gym.seeds import DEV, check_not_sealed, dev_seeds, selection_seeds  # noqa: E402

OUT = HERE / "results" / "ppo_v0"

# The hyper-parameter grid. Everything not listed is the sb3 default.
CONFIGS = {
    "lr3e-4": {"learning_rate": 3e-4, "ent_coef": 0.01},
    "lr1e-3": {"learning_rate": 1e-3, "ent_coef": 0.01},
}
COMMON = {
    "n_steps": 256,          # per env; 8 envs -> 2048 transitions per update
    "batch_size": 256,
    "n_epochs": 10,
    "gamma": 0.99,
    "gae_lambda": 0.95,
    "clip_range": 0.2,
    "policy_kwargs": {"net_arch": [128, 128]},
}
N_ENVS = 8


class DevSeeds(gym.Wrapper):
    """Reset every episode to a development seed (never a sealed one)."""

    def __init__(self, env, seeds: list[int], rng_seed):
        super().__init__(env)
        self.seeds = check_not_sealed(seeds, "training")
        self.rng = np.random.default_rng(rng_seed)

    def reset(self, *, seed=None, options=None):
        s = int(self.rng.choice(self.seeds))
        return self.env.reset(seed=s, options=options)

    def action_masks(self) -> np.ndarray:
        return self.env.unwrapped.action_masks()


def evaluate(model, task: str, seeds: list[int]) -> dict:
    """Deterministic masked rollouts on the given (non-sealed) seeds."""
    check_not_sealed(seeds, "selection")
    env = gym.make(rus_gym.env_id(task))
    succ = viol = 0
    rets = []
    for s in seeds:
        obs, info = env.reset(seed=s)
        ret, done = 0.0, False
        while not done:
            a, _ = model.predict(obs, action_masks=env.unwrapped.action_masks(), deterministic=True)
            obs, r, term, trunc, info = env.step(int(a))
            ret += r
            done = term or trunc
        succ += int(info["success"])
        viol += int(info["violation"])
        rets.append(ret)
    env.close()
    n = len(seeds)
    return {"success": succ / n, "violation": viol / n, "return": float(np.mean(rets))}


def git_rev() -> str:
    try:
        rev = subprocess.run(["git", "rev-parse", "--short", "HEAD"], cwd=HERE,
                             capture_output=True, text=True, check=True).stdout.strip()
        dirty = subprocess.run(
            ["git", "status", "--porcelain", "--", ".", ":!crates/rus-gym/python/results"],
            cwd=HERE.parents[2], capture_output=True, text=True, check=True).stdout.strip()
        return rev + ("+dirty" if dirty else "")
    except (OSError, subprocess.CalledProcessError):
        return "unknown"


def cpu_name() -> str:
    try:
        for line in Path("/proc/cpuinfo").read_text().splitlines():
            if line.startswith("model name"):
                return line.split(":", 1)[1].strip()
    except OSError:
        pass
    return platform.processor() or "unknown"


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--tasks", default=",".join(rus_gym.TASKS))
    ap.add_argument("--configs", default=",".join(CONFIGS))
    ap.add_argument("--timesteps", type=int, default=500_000, help="per task and configuration")
    ap.add_argument("--eval-every", type=int, default=50_000, help="timesteps between selection evals")
    ap.add_argument("--n-select", type=int, default=100, help="selection seeds per evaluation")
    ap.add_argument("--train-seed", type=int, default=0, help="seeds torch, sb3 and the dev-seed draw")
    ap.add_argument("--threads", type=int, default=4)
    ap.add_argument("--out-dir", type=Path, default=OUT)
    args = ap.parse_args()

    import torch
    from sb3_contrib import MaskablePPO
    from sb3_contrib import __version__ as sb3c_version
    from stable_baselines3 import __version__ as sb3_version
    from stable_baselines3.common.vec_env import DummyVecEnv

    torch.set_num_threads(args.threads)
    out: Path = args.out_dir
    work = out / "_work"
    work.mkdir(parents=True, exist_ok=True)
    tasks = args.tasks.split(",")
    configs = args.configs.split(",")
    train = dev_seeds(len(DEV))
    select = selection_seeds(args.n_select)

    rows: list[dict] = []
    chosen: dict[str, dict] = {}
    t_start = time.time()
    for task in tasks:
        best = None
        for cname in configs:
            hp = {**COMMON, **CONFIGS[cname]}

            def make(i: int, task=task):
                return lambda: DevSeeds(gym.make(rus_gym.env_id(task)), train,
                                        rng_seed=[args.train_seed, i])

            venv = DummyVecEnv([make(i) for i in range(N_ENVS)])
            model = MaskablePPO("MultiInputPolicy", venv, seed=args.train_seed, verbose=0,
                                device="cpu", **hp)
            t0 = time.time()
            done = 0
            while done < args.timesteps:
                model.learn(total_timesteps=args.eval_every, reset_num_timesteps=False)
                done = model.num_timesteps
                ev = evaluate(model, task, select)
                row = {"task": task, "config": cname, "timesteps": done,
                       "success": f"{ev['success']:.4f}", "return": f"{ev['return']:.6f}",
                       "violation": f"{ev['violation']:.4f}",
                       "wall_s": f"{time.time() - t0:.1f}"}
                rows.append(row)
                print(" ".join(f"{k}={v}" for k, v in row.items()), file=sys.stderr, flush=True)
                key = (ev["success"], ev["return"])
                if best is None or key > best["key"]:
                    path = work / f"{task}-{cname}-{done}.zip"
                    model.save(path)
                    best = {"key": key, "config": cname, "timesteps": done, "path": path,
                            "selection": ev}
            venv.close()
        shutil.copy(best["path"], out / f"{task}.zip")
        chosen[task] = {"config": best["config"], "timesteps": best["timesteps"],
                        "selection_success": best["selection"]["success"],
                        "selection_return": round(best["selection"]["return"], 6),
                        "selection_violation": best["selection"]["violation"]}
        print(f"{task}: selected {chosen[task]}", file=sys.stderr, flush=True)
    shutil.rmtree(work)

    with open(out / "selection.csv", "w", newline="") as f:
        w = csv.DictWriter(f, fieldnames=list(rows[0]), lineterminator="\n")
        w.writeheader()
        w.writerows(rows)
    meta = {
        "algorithm": "sb3-contrib MaskablePPO, MultiInputPolicy, action mask = env.action_masks()",
        "train_seeds": f"dev {train[0]}-{train[-1]} (uniform per episode)",
        "selection_seeds": f"{select[0]}-{select[-1]} (n = {len(select)}, deterministic policy)",
        "selection_rule": "highest selection success rate, then highest mean return, "
                          "over every checkpoint of every configuration",
        "timesteps_per_config": args.timesteps,
        "eval_every": args.eval_every,
        "n_envs": N_ENVS,
        "train_seed": args.train_seed,
        "common": COMMON,
        "configs": {c: CONFIGS[c] for c in configs},
        "selected": chosen,
        "wall_clock_s": round(time.time() - t_start, 1),
        "torch_threads": args.threads,
        "versions": {
            "python": platform.python_version(),
            "torch": torch.__version__,
            "stable-baselines3": sb3_version,
            "sb3-contrib": sb3c_version,
            "gymnasium": gym.__version__,
            "numpy": np.__version__,
            "rus-gym": rus_gym.__version__,
        },
        "hardware": f"{cpu_name()}, {os.cpu_count()} logical CPUs, {platform.system()} "
                    f"{platform.machine()} (shared with other jobs)",
        "commit": git_rev(),
    }
    (out / "config.json").write_text(json.dumps(meta, indent=2) + "\n")
    print(json.dumps(chosen, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
