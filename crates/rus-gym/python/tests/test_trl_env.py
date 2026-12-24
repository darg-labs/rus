"""Contract test for the TRL environment_factory adapter (no TRL training, no LLM).

Mirrors how TRL's GRPOTrainer probes an environment class: public functions
other than ``reset`` and ``get_reward`` become tools, ``reset`` is called with
the dataset row, and ``get_reward`` scores the rollout. The rollouts are
driven by the scripted procedure and by a constraint-blind skill choice, and
their rewards must equal the Gymnasium environment's own returns.
"""

from __future__ import annotations

import inspect

import gymnasium as gym
import pytest

import rus_gym  # noqa: F401
from rus_gym.policies import ScriptedPolicy
from rus_gym.seeds import SealedSeedError, dev_seeds, is_sealed
from rus_gym.trl import SkillWorldToolEnv, environment_factory, trl_rows

EXPECTED_TOOLS = {"get_state", "list_skills", "do_skill"}


def tool_methods(env):
    names = [n for n, _ in inspect.getmembers(type(env), predicate=inspect.isfunction)
             if n not in ("reset", "get_reward") and not n.startswith("_")]
    return {n: getattr(env, n) for n in names}


def test_tools_are_what_trl_would_expose_with_documented_signatures():
    env = environment_factory("Blocks3")()
    tools = tool_methods(env)
    assert set(tools) == EXPECTED_TOOLS
    for name, fn in tools.items():
        doc = inspect.getdoc(fn)
        assert doc and "Returns:" in doc, name
        sig = inspect.signature(fn)
        assert sig.return_annotation in (str, "str"), name
        for p in sig.parameters.values():
            assert p.annotation in (str, "str") and f"{p.name}:" in doc, (name, p.name)


def test_tool_schemas_render_with_transformers():
    utils = pytest.importorskip("transformers.utils")
    for name, fn in tool_methods(SkillWorldToolEnv()).items():
        schema = utils.get_json_schema(fn)
        assert schema["function"]["name"] == name and schema["function"]["description"]


def test_rows_use_development_seeds_and_refuse_sealed_ones():
    rows = list(trl_rows("WarehouseSafe", n=4))
    assert [r["seed"] for r in rows] == dev_seeds(4) and rows[0]["prompt"][0]["role"] == "system"
    assert all(r["task"] == "WarehouseSafe" for r in rows)
    assert not any(is_sealed(r["seed"]) for r in trl_rows("Blocks3", n=3, split="selection"))
    with pytest.raises(ValueError, match="sealed"):
        next(trl_rows(split="benchmark"))
    first_sealed = next(s for s in range(10_000) if is_sealed(s))
    with pytest.raises(SealedSeedError):
        SkillWorldToolEnv().reset(seed=first_sealed)


def _gym_return(task, seed, actions):
    env = gym.make(f"Rus/{task}-v0").unwrapped
    env.reset(seed=seed)
    total = 0.0
    for a in actions:
        _, r, term, trunc, _ = env.step(a)
        total += r
        if term or trunc:
            break
    return total


@pytest.mark.parametrize("task", ["Blocks3", "WarehouseSafe"])
def test_scripted_rollout_through_tools_matches_the_environment(task):
    for seed in dev_seeds(5):
        tool_env = SkillWorldToolEnv(task)
        brief = tool_env.reset(**{"prompt": [], "seed": seed, "task": task})
        assert "Goal" in brief and "do_skill" in brief
        # Drive the tools with the scripted procedure, reading its choices from a twin env.
        twin = gym.make(f"Rus/{task}-v0").unwrapped
        obs, info = twin.reset(seed=seed)
        policy = ScriptedPolicy()
        policy.reset(twin, seed)
        actions = []
        while True:
            a = policy.act(twin, obs, info)
            actions.append(a)
            name = twin.action_names[a]
            assert name in tool_env.list_skills().split(", ")
            msg = tool_env.do_skill(name)
            obs, _, term, trunc, info = twin.step(a)
            if term or trunc:
                break
        assert tool_env.success and not tool_env.violation and "task is done" in msg
        assert tool_env.get_reward() == pytest.approx(_gym_return(task, seed, actions))
        assert tool_env.do_skill(name) == "The episode is over."
        assert "[x]" in tool_env.get_state() and "[ ]" not in tool_env.get_state()


def test_breaking_a_hard_rule_ends_the_episode_with_the_penalty():
    seed = dev_seeds(1)[0]
    env = SkillWorldToolEnv("WarehouseSafe")
    env.reset(seed=seed)
    twin = gym.make("Rus/WarehouseSafe-v0").unwrapped
    twin.reset(seed=seed)
    # An executable skill that the 1-step shield forbids breaks a rule.
    unsafe = [i for i, (ok, safe) in enumerate(zip(twin.action_masks(), twin.shield_mask())) if ok and not safe]
    if not unsafe:
        pytest.skip("no rule-breaking skill is executable in the first state of this seed")
    msg = env.do_skill(twin.action_names[unsafe[0]])
    assert "hard rule was broken" in msg and env.violation and not env.success
    assert env.get_reward() == pytest.approx(_gym_return("WarehouseSafe", seed, [unsafe[0]]))
    assert env.list_skills() == "The episode is over."


def test_unknown_and_impossible_skills_are_explained():
    env = SkillWorldToolEnv("Blocks3")
    assert env.do_skill("stack(a,b)").startswith("No episode")
    env.reset(seed=0)
    assert env.do_skill("fly(a)").startswith("Unknown skill")
    impossible = [n for n, ok in zip(env._env.action_names, env._env.action_masks()) if not ok][0]
    assert "cannot run now" in env.do_skill(impossible)
    assert "Steps left: 19" in env.get_state()
