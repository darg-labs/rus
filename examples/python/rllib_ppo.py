"""Register a rus environment with RLlib and train PPO with action masking.

RLlib (Ray) finds environments by name through ``ray.tune.register_env``. This
script registers ``rus`` (any ``Rus/*-v0`` ID, chosen through
``env_config``) and trains RLlib's PPO on the new API stack, on CPU, with no
remote workers (``num_env_runners=0``).

Action masking uses RLlib's ``ActionMaskingTorchRLModule`` (shipped in
``ray.rllib.examples``), which expects a ``Dict`` observation with two keys,
``action_mask`` and ``observations``. :class:`RLlibMaskedObs` builds it from
rus's own ``Dict`` (the ``state``, ``goal`` and ``forbidden`` bits and the time
fraction flattened into ``observations``; ``action_mask`` passed through as
floats). Every episode resets to a development seed
(``rus_gym.seeds.dev_seeds``, 0-999), never a sealed one.

This is plumbing: a short run checks that the environment trains end to end
under RLlib. It is not a tuned or measured baseline; the measured learned
baseline (sb3-contrib MaskablePPO) is in ``docs/baselines.md``.

    pip install -r examples/python/requirements-rl.txt
    pip install ./crates/rus-gym
    python examples/python/rllib_ppo.py --iterations 20

``--smoke`` runs two small iterations on ``Rus/Blocks3-v0`` and exits
non-zero unless the losses and episode returns are finite (CI runs it).
"""

from __future__ import annotations

import argparse
import json
import math

import gymnasium as gym
import numpy as np
from gymnasium import spaces

import rus_gym  # noqa: F401  (registers the Rus/* IDs)
from rus_gym.seeds import DEV, check_not_sealed, dev_seeds

ENV_NAME = "rus"
DEFAULT_ENV_ID = "Rus/Blocks3-v0"


class RLlibMaskedObs(gym.ObservationWrapper):
    """rus ``Dict`` observation -> ``{"action_mask", "observations"}``."""

    def __init__(self, env: gym.Env, strict: bool = False):
        super().__init__(env)
        self.strict = strict  # raise if the policy ever picks a masked-out robot
        inner = env.observation_space
        n_feats = sum(int(np.prod(s.shape)) for k, s in inner.spaces.items() if k != "action_mask")
        self.observation_space = spaces.Dict({
            "action_mask": spaces.Box(0.0, 1.0, shape=inner["action_mask"].shape, dtype=np.float32),
            "observations": spaces.Box(0.0, 1.0, shape=(n_feats,), dtype=np.float32),
        })

    def step(self, action):
        obs, reward, term, trunc, info = self.env.step(action)
        if self.strict and info.get("invalid_action"):
            raise RuntimeError(f"masked policy picked a skill whose preconditions fail: {action}")
        return self.observation(obs), reward, term, trunc, info

    def observation(self, obs):
        feats = [np.asarray(v, dtype=np.float32).ravel() for k, v in obs.items() if k != "action_mask"]
        return {
            "action_mask": np.asarray(obs["action_mask"], dtype=np.float32),
            "observations": np.concatenate(feats),
        }


class DevSeeds(gym.Wrapper):
    """Reset every episode to a development seed drawn from ``rng`` (never a sealed one)."""

    def __init__(self, env: gym.Env, rng_seed):
        super().__init__(env)
        self.pool = check_not_sealed(dev_seeds(len(DEV)), "training")
        self.rng = np.random.default_rng(rng_seed)

    def reset(self, *, seed=None, options=None):
        return self.env.reset(seed=int(self.rng.choice(self.pool)), options=options)


def env_creator(env_config: dict) -> gym.Env:
    """What ``register_env`` calls on each env runner. ``env_config`` keys:
    ``env_id`` (default ``Rus/Blocks3-v0``), ``seed`` (with the runner index,
    seeds the development-seed draw) and ``strict`` (raise on an invalid
    action; the smoke run sets it)."""
    env_id = env_config.get("env_id", DEFAULT_ENV_ID)
    rng_seed = [int(env_config.get("seed", 0)), int(getattr(env_config, "worker_index", 0))]
    return RLlibMaskedObs(DevSeeds(gym.make(env_id), rng_seed), strict=bool(env_config.get("strict")))


def build_config(env_id: str, seed: int, batch: int, strict: bool = False):
    from ray.rllib.algorithms.ppo import PPOConfig
    from ray.rllib.core.rl_module.rl_module import RLModuleSpec
    from ray.rllib.examples.rl_modules.classes.action_masking_rlm import ActionMaskingTorchRLModule
    from ray.tune.registry import register_env

    register_env(ENV_NAME, env_creator)
    return (
        PPOConfig()
        .environment(ENV_NAME, env_config={"env_id": env_id, "seed": seed, "strict": strict})
        .env_runners(num_env_runners=0, num_envs_per_env_runner=1)
        .learners(num_learners=0)
        .training(
            train_batch_size_per_learner=batch,
            minibatch_size=max(32, batch // 4),
            num_epochs=4,
            lr=3e-4,
            gamma=0.99,
        )
        .rl_module(
            rl_module_spec=RLModuleSpec(
                module_class=ActionMaskingTorchRLModule,
                model_config={"fcnet_hiddens": [64, 64], "fcnet_activation": "tanh"},
            )
        )
        .debugging(seed=seed)
    )


def summarise(result: dict) -> dict:
    from ray.rllib.core import DEFAULT_MODULE_ID
    from ray.rllib.utils.metrics import (
        ENV_RUNNER_RESULTS,
        EPISODE_RETURN_MEAN,
        LEARNER_RESULTS,
        NUM_ENV_STEPS_SAMPLED_LIFETIME,
        NUM_EPISODES_LIFETIME,
    )

    env = result.get(ENV_RUNNER_RESULTS, {})
    learner = result.get(LEARNER_RESULTS, {}).get(DEFAULT_MODULE_ID, {})
    return {
        "iteration": result.get("training_iteration"),
        "env_steps": env.get(NUM_ENV_STEPS_SAMPLED_LIFETIME),
        "episodes": env.get(NUM_EPISODES_LIFETIME),
        "episode_return_mean": env.get(EPISODE_RETURN_MEAN),
        "total_loss": learner.get("total_loss"),
        "policy_loss": learner.get("policy_loss"),
        "vf_loss": learner.get("vf_loss"),
        "entropy": learner.get("entropy"),
    }


def main(argv=None) -> list[dict]:
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    p.add_argument("--env-id", default=DEFAULT_ENV_ID)
    p.add_argument("--seed", type=int, default=0)
    p.add_argument("--iterations", type=int, default=20)
    p.add_argument("--batch", type=int, default=2000, help="env steps per training iteration")
    p.add_argument("--smoke", action="store_true",
                   help="2 iterations of 256 steps on Rus/Blocks3-v0; fail unless metrics are finite")
    args = p.parse_args(argv)
    if args.smoke:
        args.env_id, args.iterations, args.batch = DEFAULT_ENV_ID, 2, 256

    import ray

    ray.init(num_cpus=2, include_dashboard=False, log_to_driver=False, ignore_reinit_error=True)
    algo = build_config(args.env_id, args.seed, args.batch, strict=args.smoke).build_algo()
    rows = []
    try:
        for _ in range(args.iterations):
            row = summarise(algo.train())
            rows.append(row)
            print(json.dumps(row), flush=True)
    finally:
        algo.stop()
        ray.shutdown()

    if args.smoke:
        last = rows[-1]
        for key in ("total_loss", "policy_loss", "vf_loss", "entropy", "episode_return_mean"):
            assert last[key] is not None and math.isfinite(float(last[key])), f"{key} not finite: {last}"
        assert last["episodes"] and last["episodes"] > 0, f"no episode finished: {last}"
    return rows


if __name__ == "__main__":
    main()
