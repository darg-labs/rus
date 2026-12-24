"""The rus skill world as an OpenEnv ``MCPEnvironment`` (experimental).

The episode logic is :class:`rus_gym.trl.SkillWorldToolEnv`, the TRL
``environment_factory`` adapter, so the two interfaces give the same rewards.
The agent is the planner: ``get_state`` (facts, goals, hard rules, steps left),
``list_skills`` (skills whose preconditions hold now) and ``do_skill`` (run one).
The world checks every step exactly, as in ``Rus/*-v0``. The episode ends when
every goal holds, a hard rule is broken, the task's step budget is used up, or
the tool-call budget runs out. The terminal observation carries ``done=True``
and ``reward`` = the episode's return under the environment's own reward
(``docs/environment.md#reward``).

Tool calls count toward the episode, and return ``done`` and ``reward``, when
sent as ``step(CallToolAction(...))``; OpenEnv's ``call_tool`` is the plain MCP
path and does not.
"""

from __future__ import annotations

from typing import Any, Optional
from uuid import uuid4

from fastmcp import FastMCP
from openenv.core.env_server.mcp_environment import MCPEnvironment
from openenv.core.env_server.mcp_types import CallToolAction
from openenv.core.env_server.types import Action, Observation, State

from rus_gym import HARD_TASKS, TASKS
from rus_gym.seeds import DEV, check_not_sealed
from rus_gym.trl import SkillWorldToolEnv

TOOLS = ("get_state", "list_skills", "do_skill")
# Held-out families exist only for sealed seeds, which the server refuses.
ALL_TASKS = (*TASKS, *HARD_TASKS)


class RusSkillsState(State):
    """Episode state: task, seed, skills run, and the outcome once done."""

    task: str = ""
    seed: int = -1
    done: bool = False
    episode_return: float = 0.0
    success: bool = False
    violation: bool = False


class RusSkillsEnvironment(MCPEnvironment):
    """One ``Rus/<task>-v0`` episode per reset, operated through MCP tools.

    Args:
        task: default task (``Blocks3``, ``WarehouseSafe``, ...; see ``rus_gym.TASKS``).
        max_tool_calls: tool calls allowed per episode before it ends with the return so far.
    """

    SUPPORTS_CONCURRENT_SESSIONS = True

    def __init__(self, task: str = "WarehouseSafe", max_tool_calls: int = 200):
        _check_task(task)
        self.task = task
        self.max_tool_calls = max_tool_calls
        self._env = SkillWorldToolEnv(task)
        self._next_seed = DEV.start
        env = lambda: self._env  # noqa: E731  (tools always see the current episode)

        mcp = FastMCP("rus_skills")

        @mcp.tool
        def get_state() -> str:
            """Describe the current state: the facts that hold, each goal fact and whether it
            holds, the hard rules, and how many skills are left in the step budget."""
            return env().get_state()

        @mcp.tool
        def list_skills() -> str:
            """List the skills whose preconditions hold now, comma-separated. A listed skill can
            still break a hard rule."""
            return env().list_skills()

        @mcp.tool
        def do_skill(skill: str) -> str:
            """Run one ground skill exactly as list_skills names it, for example move(r1,a,b).
            The world checks its preconditions, the goals and the hard rules; breaking a hard
            rule ends the episode with a penalty."""
            return env().do_skill(skill)

        super().__init__(mcp)
        self._state = RusSkillsState(episode_id=str(uuid4()), step_count=0)
        self._final: Optional[Observation] = None

    # ------------------------------------------------------------------ OpenEnv API

    def reset(
        self,
        seed: Optional[int] = None,
        episode_id: Optional[str] = None,
        task: Optional[str] = None,
        **kwargs: Any,
    ) -> Observation:
        """Start an episode. Without a seed, development seeds 0, 1, 2, ... are used in turn.
        Sealed seeds (the benchmark and its reserve) are refused."""
        task = task or self.task
        _check_task(task)
        if seed is None:
            seed = self._next_seed
            self._next_seed = DEV.start + (self._next_seed + 1 - DEV.start) % len(DEV)
        seed = check_not_sealed(int(seed), purpose="the OpenEnv server")[0]
        briefing = self._env.reset(seed=seed, task=task)
        self._state = RusSkillsState(episode_id=episode_id or str(uuid4()), step_count=0, task=task, seed=seed)
        self._final = None
        return Observation(
            done=False,
            reward=0.0,
            metadata={"briefing": briefing, "task": task, "seed": seed, "tools": list(TOOLS)},
        )

    def _step_impl(self, action: Action, timeout_s: Optional[float] = None, **kwargs: Any) -> Observation:
        return Observation(
            done=False,
            reward=0.0,
            metadata={"error": f"unsupported action {type(action).__name__}; use the MCP tools {list(TOOLS)}"},
        )

    def _after_tool(self, action: Action, obs: Observation) -> Observation:
        if isinstance(action, CallToolAction):
            self._state.step_count += 1
        env = self._env
        self._state.episode_return = env.get_reward()
        self._state.success, self._state.violation = env.success, env.violation
        started = env._env is not None
        if started and (env._done or self._state.step_count >= self.max_tool_calls):
            self._state.done = True
            obs.done = True
            obs.reward = env.get_reward()
            obs.metadata = {
                **obs.metadata,
                "result": {"return": env.get_reward(), "success": env.success, "violation": env.violation},
            }
            self._final = obs.model_copy(deep=True)
        else:
            obs.reward = 0.0
        return obs

    def step(self, action: Action, timeout_s: Optional[float] = None, **kwargs: Any) -> Observation:
        if self._final is not None:
            return self._final.model_copy(deep=True)
        return self._after_tool(action, super().step(action, timeout_s=timeout_s, **kwargs))

    async def step_async(self, action: Action, timeout_s: Optional[float] = None, **kwargs: Any) -> Observation:
        if self._final is not None:
            return self._final.model_copy(deep=True)
        obs = await super().step_async(action, timeout_s=timeout_s, **kwargs)
        return self._after_tool(action, obs)

    @property
    def state(self) -> RusSkillsState:
        return self._state


def _check_task(task: str) -> None:
    if task not in ALL_TASKS:
        raise ValueError(f"unknown task {task!r}; known: {sorted(ALL_TASKS)}")
