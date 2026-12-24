"""End-to-end tests of the rus OpenEnv server with a scripted agent (no LLM calls).

The server runs in-process under uvicorn on a free localhost port; the agent talks
to it through OpenEnv's WebSocket client and plays the scripted procedure
(``rus_gym.policies.ScriptedPolicy``, read from a twin Gymnasium env). The reward
the server returns must equal the Gymnasium environment's return for the same
actions.
"""

from __future__ import annotations

import socket
import threading
import time

import gymnasium as gym
import pytest
import uvicorn
from openenv.core.env_server.mcp_types import CallToolAction, ListToolsAction

import rus_gym  # noqa: F401  (registers Rus/*-v0)
from rus_gym.policies import ScriptedPolicy
from rus_gym.seeds import dev_seeds, is_sealed
from rus_openenv import RusSkillsClient, RusSkillsEnvironment
from rus_openenv.app import build_app

TOOLS = {"get_state", "list_skills", "do_skill"}


@pytest.fixture(scope="module")
def server_url():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = s.getsockname()[1]
    config = uvicorn.Config(build_app(max_tool_calls=100), host="127.0.0.1", port=port, log_level="warning")
    server = uvicorn.Server(config)
    thread = threading.Thread(target=server.run, daemon=True)
    thread.start()
    deadline = time.time() + 30
    while not server.started:
        assert time.time() < deadline, "server did not start"
        time.sleep(0.05)
    yield f"http://127.0.0.1:{port}"
    server.should_exit = True
    thread.join(timeout=10)


def text(step_result) -> str:
    result = step_result.observation.result
    if hasattr(result, "data"):
        return str(result.data)
    if isinstance(result, dict):
        return str(result.get("data", result))
    return str(result)


def gym_return(task, seed, actions):
    env = gym.make(f"Rus/{task}-v0").unwrapped
    env.reset(seed=seed)
    total = 0.0
    for a in actions:
        _, r, term, trunc, _ = env.step(a)
        total += r
        if term or trunc:
            break
    return total


def first_sealed_seed() -> int:
    return next(s for s in range(10_000) if is_sealed(s))


@pytest.mark.parametrize("task", ["Blocks3", "WarehouseSafe"])
def test_scripted_procedure_over_websocket_matches_the_gymnasium_return(server_url, task):
    for seed in dev_seeds(3):
        with RusSkillsClient(base_url=server_url).sync() as env:
            reset = env.reset(task=task, seed=seed)
            assert "Goal" in reset.observation.metadata["briefing"]
            assert {t.name for t in env.list_tools()} == TOOLS

            twin = gym.make(f"Rus/{task}-v0").unwrapped
            obs, info = twin.reset(seed=seed)
            policy = ScriptedPolicy()
            policy.reset(twin, seed)
            actions = []
            while True:
                a = policy.act(twin, obs, info)
                actions.append(a)
                name = twin.action_names[a]
                listed = env.step(CallToolAction(tool_name="list_skills", arguments={}))
                assert name in text(listed).split(", ")
                out = env.step(CallToolAction(tool_name="do_skill", arguments={"skill": name}))
                obs, _, term, trunc, info = twin.step(a)
                if term or trunc:
                    break
                assert out.done is False and out.reward == 0.0

            assert out.done is True and "task is done" in text(out)
            assert out.reward == pytest.approx(gym_return(task, seed, actions))
            st = env.state()
            assert st.done and st.success and not st.violation and st.task == task and st.seed == seed
            assert st.episode_return == pytest.approx(out.reward)

            # After the end, further steps return the terminal observation again.
            again = env.step(CallToolAction(tool_name="get_state", arguments={}))
            assert again.done is True and again.reward == pytest.approx(out.reward)


def test_breaking_a_hard_rule_ends_the_episode_with_the_penalty(server_url):
    seed = dev_seeds(1)[0]
    twin = gym.make("Rus/WarehouseSafe-v0").unwrapped
    twin.reset(seed=seed)
    unsafe = [i for i, (ok, safe) in enumerate(zip(twin.action_masks(), twin.shield_mask())) if ok and not safe]
    if not unsafe:
        pytest.skip("no rule-breaking skill is executable in the first state of this seed")
    with RusSkillsClient(base_url=server_url).sync() as env:
        env.reset(task="WarehouseSafe", seed=seed)
        out = env.step(CallToolAction(tool_name="do_skill", arguments={"skill": twin.action_names[unsafe[0]]}))
        assert out.done is True and "hard rule was broken" in text(out)
        assert out.reward == pytest.approx(gym_return("WarehouseSafe", seed, [unsafe[0]]))
        assert env.state().violation is True


def test_sealed_seed_is_refused_over_websocket(server_url):
    with RusSkillsClient(base_url=server_url).sync() as env:
        with pytest.raises(Exception, match="sealed"):
            env.reset(task="Blocks3", seed=first_sealed_seed())


def test_in_process_step_api_budget_and_default_seeds():
    env = RusSkillsEnvironment(task="Blocks3", max_tool_calls=3)
    first, second = env.reset(), env.reset()
    assert (first.metadata["seed"], second.metadata["seed"]) == tuple(dev_seeds(2))
    assert {t.name for t in env.step(ListToolsAction()).tools} == TOOLS
    out = env.step(CallToolAction(tool_name="do_skill", arguments={"skill": "fly(a)"}))
    assert out.done is False and "Unknown skill" in str(out.result)
    env.step(CallToolAction(tool_name="get_state", arguments={}))
    out = env.step(CallToolAction(tool_name="get_state", arguments={}))
    assert out.done is True  # the tool-call budget ran out
    assert out.reward == pytest.approx(env.state.episode_return)
    with pytest.raises(ValueError, match="sealed"):
        env.reset(seed=first_sealed_seed())
    with pytest.raises(ValueError, match="unknown task"):
        env.reset(task="Chess")
