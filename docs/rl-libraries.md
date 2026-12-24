# Training with RL libraries: RLlib and CleanRL-style PPO

The learned baseline in this repo uses sb3-contrib's MaskablePPO
([`baselines.md`](baselines.md#learned-baseline-maskableppo)). Two more entry
points show how the `Rus/*-v0` environments plug into other common training
stacks. Both are **plumbing only**: CI runs each for a few updates on CPU and
checks that training runs end to end with finite losses and no invalid skill.
Neither has been tuned or measured, and no result from them appears in
[`CLAIMS.md`](../CLAIMS.md).

| script | library | masking | CI smoke run |
|---|---|---|---|
| [`examples/python/rllib_ppo.py`](../examples/python/rllib_ppo.py) | RLlib (Ray 2.61, new API stack) | `ActionMaskingTorchRLModule` | 2 iterations of 256 steps on `Rus/Blocks3-v0` |
| [`examples/python/cleanrl_ppo.py`](../examples/python/cleanrl_ppo.py) | none (single-file PyTorch PPO in the style of CleanRL) | masked logits | 3 updates of 2 × 64 steps on `Rus/Blocks3-v0` and `Rus/WarehouseSafe-v0` |

The mask in both is the environment's executable-skill mask
(`obs["action_mask"]`: preconditions hold). It does not stop a skill that
breaks a hard rule; that is what the episode's violation penalty is for. To
train under the one-step shield instead, mask with `env.unwrapped.shield_mask()`
(see [#64](https://github.com/darg-labs/rus/issues/64)).

## Install

Both scripts share one pinned, CPU-only environment
([`examples/python/requirements-rl.txt`](../examples/python/requirements-rl.txt),
Linux x86-64, Python 3.12):

```bash
python -m venv .venv-rl && . .venv-rl/bin/activate
pip install -r examples/python/requirements-rl.txt --extra-index-url https://download.pytorch.org/whl/cpu
pip install ./crates/rus-gym          # needs a Rust toolchain
```

On other platforms, `pip install "ray[rllib]==2.61.0" torch` and install
`rus-gym` the same way.

## RLlib

RLlib finds environments by name. The script registers one name for every
`Rus/*-v0` ID and picks the ID through `env_config`:

```python
from ray.tune.registry import register_env
register_env("rus", env_creator)   # env_config: env_id, seed, strict
config = (PPOConfig()
          .environment("rus", env_config={"env_id": "Rus/Blocks3-v0"})
          .env_runners(num_env_runners=0)
          .rl_module(rl_module_spec=RLModuleSpec(module_class=ActionMaskingTorchRLModule)))
algo = config.build_algo()
algo.train()
```

`ActionMaskingTorchRLModule` (from `ray.rllib.examples`) needs a `Dict`
observation with keys `action_mask` and `observations`; `RLlibMaskedObs`
flattens the `state`, `goal` and `forbidden` bits and the time fraction into
`observations` and passes the mask through. The same config runs under Ray
Tune (`tune.Tuner("PPO", param_space=config)`) or with remote env runners
(`num_env_runners=N`).

```bash
python examples/python/rllib_ppo.py --env-id Rus/Blocks5-v0 --iterations 20
python examples/python/rllib_ppo.py --smoke     # what CI runs
```

## CleanRL-style PPO

`cleanrl_ppo.py` is one file of plain PyTorch with CleanRL's `ppo.py`
structure (vectorised rollouts, GAE, clipped objective, value clipping, entropy
bonus, learning-rate annealing) and invalid-action masking on the logits. It is
meant to be read and edited. It prints one JSON line per update and a summary
line.

```bash
python examples/python/cleanrl_ppo.py --env-id Rus/Blocks5-v0 --total-timesteps 200000
python examples/python/cleanrl_ppo.py --smoke     # what CI runs
```

## Seeds

Both scripts wrap the environment so that every training episode resets to a
development seed (`rus_gym.seeds.dev_seeds`, 0–999), never a sealed one, and
`test_sealed_seeds.py` scans them like every other example. Select checkpoints
on `selection_seeds()` (2000–2999); only `benchmark.py` evaluates on the
sealed benchmark seeds ([`environment.md`](environment.md#seed-splits)).
