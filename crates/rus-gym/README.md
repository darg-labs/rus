# rus-gym

Gymnasium environments over the rus symbolic skill world, from Skelf Labs.
A policy picks one ground skill per step (`pickup`, `stack`, `move`, `load`,
`unload`, ...). The world checks preconditions, subgoals and hard constraints
exactly, and the reward comes from those checks.

```bash
pip install ./crates/rus-gym          # from the repository root; needs a Rust toolchain
python examples/python/quickstart.py
```

```python
import gymnasium as gym
import rus_gym  # registers Rus/Blocks3-v0, Rus/Blocks5-v0, Rus/Warehouse-v0, Rus/WarehouseSafe-v0

env = gym.make("Rus/WarehouseSafe-v0")
obs, info = env.reset(seed=0)
print(env.unwrapped.describe())
```

- Contract (spaces, reward, termination, determinism): [`docs/environment.md`](../../docs/environment.md)
- Baselines and headroom: [`docs/baselines.md`](../../docs/baselines.md)
- Raw results: [`python/results/`](python/results)

The world itself is the Rust crate [`rus-skillworld`](../rus-skillworld). This
crate only holds the PyO3 bindings (`rus_gym._native`) and the Python package
in `python/rus_gym`.

Layout:

| Path | What |
|---|---|
| `src/lib.rs` | PyO3 bindings: `SkillWorld` (reset, step, masks, facts, copy, optimal planner) |
| `python/rus_gym/env.py` | `SkillWorldEnv`, the Gymnasium environment |
| `python/rus_gym/policies.py` | baseline policies (random, greedy, scripted, planner) |
| `python/benchmark.py` | the baseline benchmark (writes `python/results/`) |
| `python/tests/` | `check_env`, determinism, golden trajectories, reward semantics |
