"""API conformance, determinism and reward semantics of the Rus/*-v0 envs."""

import copy
import hashlib

import gymnasium as gym
import numpy as np
import pytest
from gymnasium.utils.env_checker import check_env

import rus_gym
from rus_gym import seeds
from rus_gym.policies import POLICIES, make_policy

IDS = rus_gym.ENV_IDS


def test_ids_registered():
    assert IDS == ["Rus/Blocks3-v0", "Rus/Blocks5-v0", "Rus/Warehouse-v0", "Rus/WarehouseSafe-v0"]
    for i in IDS:
        assert i in gym.registry


@pytest.mark.parametrize("env_id", IDS)
def test_check_env(env_id):
    env = gym.make(env_id)
    check_env(env.unwrapped, skip_render_check=True)
    env.close()


@pytest.mark.parametrize("env_id", IDS)
def test_render_ansi(env_id):
    env = gym.make(env_id, render_mode="ansi")
    env.reset(seed=0)
    text = env.render()
    assert "goals:" in text and "state:" in text


class _Lcg:
    """A pure-Python generator, so pinned trajectories do not depend on NumPy's streams."""

    def __init__(self, seed: int):
        self.x = seed

    def below(self, n: int) -> int:
        self.x = (self.x * 6364136223846793005 + 1442695040888963407) % 2**64
        return (self.x >> 33) % n


def _rollout(env_id, seed, n_steps=60, action_seed=0, invalid_every=5):
    """Masked-random skills, with a deliberately invalid one every few steps.

    When an episode ends, the next one starts with ``reset(seed=previous + 1)``.
    """
    env = gym.make(env_id)
    obs, info = env.reset(seed=seed)
    rng = _Lcg(action_seed)
    traj = [(obs, None, None, None, info)]
    for t in range(n_steps):
        mask = info["action_mask"]
        invalid = np.flatnonzero(mask == 0)
        pool = invalid if (t % invalid_every == invalid_every - 1 and len(invalid)) else np.flatnonzero(mask)
        a = int(pool[rng.below(len(pool))])
        obs, r, term, trunc, info = env.step(a)
        traj.append((obs, r, term, trunc, info))
        if term or trunc:
            seed += 1
            obs, info = env.reset(seed=seed)
            traj.append((obs, None, None, None, info))
    env.close()
    return traj


def _digest(traj) -> str:
    h = hashlib.sha256()
    for obs, r, term, trunc, info in traj:
        for k in sorted(obs):
            h.update(k.encode())
            h.update(np.ascontiguousarray(obs[k]).tobytes())
        h.update(repr((r, term, trunc)).encode())
        for k in sorted(info):
            v = info[k]
            h.update(k.encode())
            h.update(v.tobytes() if isinstance(v, np.ndarray) else repr(v).encode())
    return h.hexdigest()


@pytest.mark.parametrize("env_id", IDS)
def test_same_seed_same_trajectory(env_id):
    a = _rollout(env_id, seed=123)
    b = _rollout(env_id, seed=123)
    assert _digest(a) == _digest(b)
    c = _rollout(env_id, seed=124)
    assert _digest(a) != _digest(c)


# Pinned v0 trajectories: _rollout(env_id, seed=7), i.e. 60 steps of LCG-chosen
# masked-random skills with an invalid one every fifth step, seeds 7, 8, ...
# A change to any of these is a behaviour change and must bump the -vN suffix.
GOLDEN = {
    "Rus/Blocks3-v0": "a96f3663ffe0a158972939500365220fea869f300667cb5c6b82b89f480191e6",
    "Rus/Blocks5-v0": "d69096aac3fbf8923602ecf2fd970a08063f279e9915839cb842bfa2be29ec9c",
    "Rus/Warehouse-v0": "e2ece00d0b97ba4fb171e76d5e2b1d2dd125404c6b5836362868e32744e86483",
    "Rus/WarehouseSafe-v0": "04e93d98bcb46d1d12f4be8027c8d092e14f696344ac3309222b5fef09919cdc",
}


@pytest.mark.parametrize("env_id", IDS)
def test_golden_trajectory(env_id):
    assert _digest(_rollout(env_id, seed=7)) == GOLDEN[env_id]


@pytest.mark.parametrize("env_id", IDS)
def test_unseeded_resets_follow_first_seed(env_id):
    def seeds(first):
        env = gym.make(env_id)
        _, info = env.reset(seed=first)
        out = [info["episode_seed"]]
        for _ in range(3):
            _, info = env.reset()
            out.append(info["episode_seed"])
        return out

    assert seeds(5) == seeds(5)
    assert seeds(5)[0] == 5 and len(set(seeds(5))) == 4


@pytest.mark.parametrize("env_id", IDS)
def test_snapshot_restore_replays_exactly(env_id):
    env = gym.make(env_id)
    base = env.unwrapped
    obs, info = env.reset(seed=11)
    rng = np.random.default_rng(1)
    for _ in range(3):
        obs, *_ , info = env.step(int(rng.choice(np.flatnonzero(info["action_mask"]))))
        if base.world.done:
            pytest.skip("episode ended before the snapshot")
    snap = base.snapshot()
    actions = [int(a) for a in rng.integers(0, env.action_space.n, size=10)]

    def continue_from(o, i):
        out = [(o, None, None, None, i)]
        for a in actions:
            o, r, te, tr, i = env.step(a)
            out.append((o, r, te, tr, i))
            if te or tr:
                break
        return out

    first = continue_from(obs, info)
    o, i = base.restore(snap)
    second = continue_from(o, i)
    for k in obs:
        assert np.array_equal(first[0][0][k], second[0][0][k])
    assert _digest(first[1:]) == _digest(second[1:])
    # copy.copy of the native world is independent of the original.
    w = copy.copy(base.world)
    assert w.facts() == base.world.facts()


@pytest.mark.parametrize("env_id", IDS)
def test_reward_semantics(env_id):
    env = gym.make(env_id)
    base = env.unwrapped
    obs, info = env.reset(seed=3)
    # An invalid skill: no state change, reward = -STEP_COST.
    invalid = int(np.flatnonzero(info["action_mask"] == 0)[0])
    obs2, r, term, trunc, info2 = env.step(invalid)
    assert info2["invalid_action"] and not term
    assert np.array_equal(obs2["state"], obs["state"])
    assert r == pytest.approx(-rus_gym.STEP_COST)
    # Following the optimal plan: subgoal rewards telescope.
    obs, info = env.reset(seed=3)
    g, phi0 = info["goals_total"], info["goals_satisfied"]
    plan = base.world.shortest_plan()
    total = 0.0
    for a in plan:
        assert info["shield_mask"][a] == 1
        obs, r, term, trunc, info = env.step(a)
        total += r
    assert term and info["success"] and not info["violation"]
    assert info["goals_satisfied"] == g
    expected = (g - phi0) / g - rus_gym.STEP_COST * len(plan) + rus_gym.SUCCESS_BONUS
    assert total == pytest.approx(expected)
    # The goal vector in the observation is exactly the goal facts.
    goal_names = [n for n, b in zip(base.fluent_names, obs["goal"]) if b]
    assert goal_names == base.world.goal_facts()
    with pytest.raises(RuntimeError):
        env.step(0)


def test_violation_terminates_with_penalty():
    env = gym.make("Rus/WarehouseSafe-v0")
    for seed in range(50):
        _, info = env.reset(seed=seed)
        unsafe = np.flatnonzero((info["action_mask"] == 1) & (info["shield_mask"] == 0))
        if len(unsafe):
            _, r, term, trunc, info = env.step(int(unsafe[0]))
            assert term and info["violation"] and not info["success"]
            assert r <= -rus_gym.VIOLATION_PENALTY
            return
    pytest.fail("no seed offered an unsafe first skill")


@pytest.mark.parametrize("env_id", IDS)
@pytest.mark.parametrize("policy", ["scripted", "planner"])
def test_scripted_and_planner_always_succeed(env_id, policy):
    env = gym.make(env_id)
    for seed in seeds.dev_seeds(10):
        obs, info = env.reset(seed=seed)
        p = make_policy(policy)
        p.reset(env.unwrapped, seed)
        done = False
        while not done:
            obs, r, te, tr, info = env.step(p.act(env.unwrapped, obs, info))
            done = te or tr
        assert info["success"] and not info["violation"], (env_id, policy, seed)


def test_policies_construct():
    for name in POLICIES:
        assert make_policy(name).name == name
