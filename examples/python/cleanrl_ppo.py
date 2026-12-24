"""CleanRL-style single-file PPO with invalid-action masking on Rus/Blocks3-v0.

One file, plain PyTorch, no RL library: the structure follows CleanRL's
``ppo.py`` (vectorised rollouts, GAE, clipped surrogate, value clipping,
entropy bonus, global gradient clipping, linear learning-rate annealing), with
the logits of invalid actions set to a large negative number before sampling,
as in CleanRL's invalid-action-masking variant (Huang and Ontañón, 2020).

rus observations are a ``Dict`` of bit vectors (``state``, ``goal``,
``forbidden``), the elapsed-time fraction and ``action_mask`` (skills whose
preconditions hold). Everything except the mask is flattened into one vector
for a plain MLP; the mask is applied to the logits. Every training episode
resets to a development seed (``rus_gym.seeds.dev_seeds``, 0-999), never a
sealed one (``docs/environment.md``).

This is plumbing: a short run checks that the environment trains end to end
with a hand-written PPO loop. It is not a tuned or measured baseline; the
measured learned baselines are in ``docs/baselines.md``.

    pip install -r examples/python/requirements-rl.txt
    pip install ./crates/rus-gym
    python examples/python/cleanrl_ppo.py --total-timesteps 50000

``--smoke`` runs a few updates and exits non-zero unless every loss and the
episode statistics are finite (CI runs it).
"""

from __future__ import annotations

import argparse
import json
import math
import random
import time

import gymnasium as gym
import numpy as np
import torch
import torch.nn as nn
from torch.distributions.categorical import Categorical

import rus_gym  # noqa: F401  (registers the Rus/* IDs)
from rus_gym.seeds import DEV, check_not_sealed, dev_seeds


def parse_args(argv=None):
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    p.add_argument("--env-id", default="Rus/Blocks3-v0")
    p.add_argument("--seed", type=int, default=0, help="seeds torch, numpy and the episode-seed draw")
    p.add_argument("--total-timesteps", type=int, default=50_000)
    p.add_argument("--learning-rate", type=float, default=2.5e-4)
    p.add_argument("--num-envs", type=int, default=4)
    p.add_argument("--num-steps", type=int, default=128, help="rollout length per env per update")
    p.add_argument("--anneal-lr", action=argparse.BooleanOptionalAction, default=True)
    p.add_argument("--gamma", type=float, default=0.99)
    p.add_argument("--gae-lambda", type=float, default=0.95)
    p.add_argument("--num-minibatches", type=int, default=4)
    p.add_argument("--update-epochs", type=int, default=4)
    p.add_argument("--clip-coef", type=float, default=0.2)
    p.add_argument("--ent-coef", type=float, default=0.01)
    p.add_argument("--vf-coef", type=float, default=0.5)
    p.add_argument("--max-grad-norm", type=float, default=0.5)
    p.add_argument("--smoke", action="store_true",
                   help="3 short updates on 2 envs; fail unless losses and returns are finite")
    args = p.parse_args(argv)
    if args.smoke:
        args.num_envs, args.num_steps = 2, 64
        args.total_timesteps = 3 * args.num_envs * args.num_steps
    args.batch_size = args.num_envs * args.num_steps
    args.minibatch_size = args.batch_size // args.num_minibatches
    args.num_iterations = max(1, args.total_timesteps // args.batch_size)
    return args


class DevSeeds(gym.Wrapper):
    """Reset every episode to a development seed drawn from ``rng`` (never a sealed one)."""

    def __init__(self, env: gym.Env, rng_seed):
        super().__init__(env)
        self.pool = check_not_sealed(dev_seeds(len(DEV)), "training")
        self.rng = np.random.default_rng(rng_seed)

    def reset(self, *, seed=None, options=None):
        return self.env.reset(seed=int(self.rng.choice(self.pool)), options=options)


def make_env(env_id: str, seed: int, idx: int):
    def thunk():
        return ScalarInfo(DevSeeds(gym.make(env_id), rng_seed=[seed, idx]))
    return thunk


class ScalarInfo(gym.Wrapper):
    """Keep only scalar ``info`` entries, so the vector env can stack them."""

    @staticmethod
    def _keep(info: dict) -> dict:
        return {k: v for k, v in info.items() if isinstance(v, (bool, int, float, np.bool_, np.number))}

    def reset(self, **kwargs):
        obs, info = self.env.reset(**kwargs)
        return obs, self._keep(info)

    def step(self, action):
        obs, reward, term, trunc, info = self.env.step(action)
        return obs, reward, term, trunc, self._keep(info)


def flatten_obs(obs) -> tuple[np.ndarray, np.ndarray | None]:
    """(features, action mask) from a batched observation.

    Dict observations are flattened key by key (sorted, as Gymnasium orders
    them) with ``action_mask`` split off; Box observations have no mask.
    """
    if isinstance(obs, dict):
        mask = obs.get("action_mask")
        n = next(iter(obs.values())).shape[0]
        feats = [np.asarray(v, dtype=np.float32).reshape(n, -1) for k, v in obs.items() if k != "action_mask"]
        return np.concatenate(feats, axis=1), (None if mask is None else np.asarray(mask, dtype=bool))
    return np.asarray(obs, dtype=np.float32).reshape(obs.shape[0], -1), None


def layer_init(layer, std=np.sqrt(2), bias_const=0.0):
    torch.nn.init.orthogonal_(layer.weight, std)
    torch.nn.init.constant_(layer.bias, bias_const)
    return layer


class Agent(nn.Module):
    def __init__(self, obs_dim: int, n_actions: int):
        super().__init__()
        self.critic = nn.Sequential(
            layer_init(nn.Linear(obs_dim, 64)), nn.Tanh(),
            layer_init(nn.Linear(64, 64)), nn.Tanh(),
            layer_init(nn.Linear(64, 1), std=1.0),
        )
        self.actor = nn.Sequential(
            layer_init(nn.Linear(obs_dim, 64)), nn.Tanh(),
            layer_init(nn.Linear(64, 64)), nn.Tanh(),
            layer_init(nn.Linear(64, n_actions), std=0.01),
        )

    def get_value(self, x):
        return self.critic(x)

    def get_action_and_value(self, x, mask, action=None):
        logits = self.actor(x)
        # Masked logits: invalid actions get probability ~0 and no gradient.
        logits = torch.where(mask, logits, torch.tensor(-1e8, dtype=logits.dtype))
        probs = Categorical(logits=logits)
        if action is None:
            action = probs.sample()
        # Entropy over valid actions only (masked terms contribute 0).
        p_log_p = probs.logits * probs.probs
        entropy = -torch.where(mask, p_log_p, torch.zeros_like(p_log_p)).sum(-1)
        return action, probs.log_prob(action), entropy, self.critic(x)


def main(argv=None) -> dict:
    args = parse_args(argv)
    random.seed(args.seed)
    np.random.seed(args.seed)
    torch.manual_seed(args.seed)
    torch.backends.cudnn.deterministic = True
    torch.set_num_threads(1)
    device = torch.device("cpu")

    # SAME_STEP autoreset: the step that ends an episode already returns the
    # next episode's first observation, as CleanRL's loop expects.
    envs = gym.vector.SyncVectorEnv(
        [make_env(args.env_id, args.seed, i) for i in range(args.num_envs)],
        autoreset_mode=gym.vector.AutoresetMode.SAME_STEP,
    )
    assert isinstance(envs.single_action_space, gym.spaces.Discrete), "only Discrete actions are supported"
    n_actions = int(envs.single_action_space.n)

    obs_raw, _ = envs.reset(seed=args.seed)
    next_x, next_mask = flatten_obs(obs_raw)
    if next_mask is None:
        next_mask = np.ones((args.num_envs, n_actions), dtype=bool)
    obs_dim = next_x.shape[1]

    agent = Agent(obs_dim, n_actions).to(device)
    optimizer = torch.optim.Adam(agent.parameters(), lr=args.learning_rate, eps=1e-5)

    obs = torch.zeros((args.num_steps, args.num_envs, obs_dim))
    masks = torch.zeros((args.num_steps, args.num_envs, n_actions), dtype=torch.bool)
    actions = torch.zeros((args.num_steps, args.num_envs), dtype=torch.long)
    logprobs = torch.zeros((args.num_steps, args.num_envs))
    rewards = torch.zeros((args.num_steps, args.num_envs))
    dones = torch.zeros((args.num_steps, args.num_envs))
    values = torch.zeros((args.num_steps, args.num_envs))

    next_obs = torch.tensor(next_x)
    next_mask_t = torch.tensor(next_mask)
    next_done = torch.zeros(args.num_envs)
    ep_return = np.zeros(args.num_envs)
    ep_len = np.zeros(args.num_envs, dtype=int)
    finished_returns: list[float] = []
    finished_lengths: list[int] = []
    invalid_actions = 0
    global_step = 0
    start = time.time()
    history = []

    for iteration in range(1, args.num_iterations + 1):
        if args.anneal_lr:
            frac = 1.0 - (iteration - 1.0) / args.num_iterations
            optimizer.param_groups[0]["lr"] = frac * args.learning_rate

        for step in range(args.num_steps):
            global_step += args.num_envs
            obs[step], masks[step], dones[step] = next_obs, next_mask_t, next_done
            with torch.no_grad():
                action, logprob, _, value = agent.get_action_and_value(next_obs, next_mask_t)
            values[step] = value.flatten()
            actions[step], logprobs[step] = action, logprob

            obs_raw, reward, term, trunc, info = envs.step(action.numpy())
            invalid_actions += int(np.sum(info.get("invalid_action", np.zeros(args.num_envs, dtype=bool))))
            done = np.logical_or(term, trunc)
            rewards[step] = torch.tensor(reward, dtype=torch.float32)
            ep_return += reward
            ep_len += 1
            for i in np.flatnonzero(done):
                finished_returns.append(float(ep_return[i]))
                finished_lengths.append(int(ep_len[i]))
                ep_return[i], ep_len[i] = 0.0, 0
            x, m = flatten_obs(obs_raw)
            next_obs = torch.tensor(x)
            next_mask_t = torch.tensor(m if m is not None else np.ones((args.num_envs, n_actions), dtype=bool))
            next_done = torch.tensor(done, dtype=torch.float32)

        # Generalised advantage estimation (bootstrapped from the last value).
        with torch.no_grad():
            next_value = agent.get_value(next_obs).reshape(1, -1)
            advantages = torch.zeros_like(rewards)
            lastgaelam = 0
            for t in reversed(range(args.num_steps)):
                if t == args.num_steps - 1:
                    nextnonterminal, nextvalues = 1.0 - next_done, next_value
                else:
                    nextnonterminal, nextvalues = 1.0 - dones[t + 1], values[t + 1]
                delta = rewards[t] + args.gamma * nextvalues * nextnonterminal - values[t]
                advantages[t] = lastgaelam = delta + args.gamma * args.gae_lambda * nextnonterminal * lastgaelam
            returns = advantages + values

        b_obs = obs.reshape((-1, obs_dim))
        b_masks = masks.reshape((-1, n_actions))
        b_logprobs, b_actions = logprobs.reshape(-1), actions.reshape(-1)
        b_advantages, b_returns, b_values = advantages.reshape(-1), returns.reshape(-1), values.reshape(-1)

        b_inds = np.arange(args.batch_size)
        clipfracs = []
        for _epoch in range(args.update_epochs):
            np.random.shuffle(b_inds)
            for start_i in range(0, args.batch_size, args.minibatch_size):
                mb = b_inds[start_i:start_i + args.minibatch_size]
                _, newlogprob, entropy, newvalue = agent.get_action_and_value(b_obs[mb], b_masks[mb], b_actions[mb])
                logratio = newlogprob - b_logprobs[mb]
                ratio = logratio.exp()
                with torch.no_grad():
                    approx_kl = ((ratio - 1) - logratio).mean()
                    clipfracs.append(((ratio - 1.0).abs() > args.clip_coef).float().mean().item())
                mb_adv = b_advantages[mb]
                mb_adv = (mb_adv - mb_adv.mean()) / (mb_adv.std() + 1e-8)
                pg_loss = torch.max(-mb_adv * ratio,
                                    -mb_adv * torch.clamp(ratio, 1 - args.clip_coef, 1 + args.clip_coef)).mean()
                newvalue = newvalue.view(-1)
                v_unclipped = (newvalue - b_returns[mb]) ** 2
                v_clipped = b_values[mb] + torch.clamp(newvalue - b_values[mb], -args.clip_coef, args.clip_coef)
                v_loss = 0.5 * torch.max(v_unclipped, (v_clipped - b_returns[mb]) ** 2).mean()
                entropy_loss = entropy.mean()
                loss = pg_loss - args.ent_coef * entropy_loss + v_loss * args.vf_coef
                optimizer.zero_grad()
                loss.backward()
                nn.utils.clip_grad_norm_(agent.parameters(), args.max_grad_norm)
                optimizer.step()

        row = {
            "iteration": iteration,
            "global_step": global_step,
            "policy_loss": float(pg_loss.item()),
            "value_loss": float(v_loss.item()),
            "entropy": float(entropy_loss.item()),
            "approx_kl": float(approx_kl.item()),
            "clipfrac": float(np.mean(clipfracs)),
            "episodes": len(finished_returns),
            "mean_return_last10": float(np.mean(finished_returns[-10:])) if finished_returns else None,
            "sps": int(global_step / (time.time() - start)),
        }
        history.append(row)
        print(json.dumps(row), flush=True)

    envs.close()
    summary = {
        "env_id": args.env_id,
        "seed": args.seed,
        "global_step": global_step,
        "episodes": len(finished_returns),
        "mean_return": float(np.mean(finished_returns)) if finished_returns else None,
        "mean_length": float(np.mean(finished_lengths)) if finished_lengths else None,
        "invalid_actions": invalid_actions,
        "final": history[-1],
    }
    print(json.dumps({"summary": summary}), flush=True)
    if args.smoke:
        losses = [history[-1][k] for k in ("policy_loss", "value_loss", "entropy", "approx_kl")]
        assert all(math.isfinite(v) for v in losses), f"non-finite loss: {history[-1]}"
        assert invalid_actions == 0, f"masked sampling produced {invalid_actions} invalid actions"
        assert finished_returns, "no episode finished in the smoke run"
    return summary


if __name__ == "__main__":
    main()
