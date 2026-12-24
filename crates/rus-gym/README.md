# rus-gym

Gymnasium environments over the rus symbolic skill world, from Darg Labs.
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

For language-model planners there is a TRL `environment_factory` adapter
(experimental): the model reads the task and calls three tools, `get_state`,
`list_skills` and `do_skill`, and the reward is the episode's return under the
same exact reward.

```python
from datasets import Dataset
from trl import GRPOConfig, GRPOTrainer
from rus_gym.trl import environment_factory, trl_rows   # TRL is not a dependency

rows = list(trl_rows("WarehouseSafe", n=256))           # development seeds only
GRPOTrainer(model="Qwen/Qwen3-1.7B", train_dataset=Dataset.from_list(rows),
            environment_factory=environment_factory("WarehouseSafe"),
            args=GRPOConfig(output_dir="out")).train()
```

It follows the same pattern as WareMax's operator environment
([`integrations/trl`](https://github.com/darg-labs/waremax/tree/main/integrations/trl)).
An OpenEnv server over the same episodes is in
[`integrations/openenv`](https://github.com/darg-labs/rus/tree/main/integrations/openenv).
`python/tests/test_trl_env.py` checks the contract and that scripted rollouts
through the tools score exactly what the Gymnasium environment returns. No
model has been trained with it.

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
| `python/rus_gym/trl.py` | TRL `environment_factory` adapter for language-model planners (experimental) |
| `python/benchmark.py` | the baseline benchmark (writes `python/results/`) |
| `python/tests/` | `check_env`, determinism, golden trajectories, reward semantics |
