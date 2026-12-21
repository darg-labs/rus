"""The Gymnasium environment over the rus symbolic skill world."""

from __future__ import annotations

from typing import Any

import gymnasium as gym
import numpy as np
from gymnasium import spaces

from rus_gym._native import SkillWorld

_SEED_BOUND = 2**63 - 1


def _bytes(b) -> np.ndarray:
    return np.frombuffer(bytes(b), dtype=np.int8).copy()


class SkillWorldEnv(gym.Env):
    """Pick one ground skill per step; the symbolic layer verifies the result.

    ``task`` names a task family (``"Blocks3"``, ``"Blocks5"``, ``"Warehouse"``,
    ``"WarehouseSafe"``, or one of the hard-band families); ``reset(seed=s)``
    generates instance ``s`` of it. Held-out families raise ``ValueError`` on
    any seed outside the sealed range.
    The contract (spaces, reward, termination, determinism) is documented in
    ``docs/environment.md``.
    """

    metadata = {"render_modes": ["ansi"], "render_fps": 4}

    def __init__(self, task: str = "Blocks3", render_mode: str | None = None):
        if render_mode is not None and render_mode not in self.metadata["render_modes"]:
            raise ValueError(f"unsupported render_mode {render_mode!r}")
        self.render_mode = render_mode
        self.world = SkillWorld(task)
        self.task = task
        n_f, n_a = self.world.n_fluents, self.world.n_actions
        self.observation_space = spaces.Dict(
            {
                "state": spaces.MultiBinary(n_f),
                "goal": spaces.MultiBinary(n_f),
                "forbidden": spaces.MultiBinary(n_f),
                "action_mask": spaces.MultiBinary(n_a),
                "time": spaces.Box(0.0, 1.0, shape=(1,), dtype=np.float32),
            }
        )
        self.action_space = spaces.Discrete(n_a)
        self.fluent_names: list[str] = list(self.world.fluent_names)
        self.action_names: list[str] = list(self.world.action_names)
        self._goal = self._forbidden = None

    # -- Gymnasium API -------------------------------------------------------
    def reset(self, *, seed: int | None = None, options: dict[str, Any] | None = None):
        super().reset(seed=seed)
        if seed is not None:
            episode_seed = int(seed)
        else:
            episode_seed = int(self.np_random.integers(0, _SEED_BOUND))
        self.world.reset(episode_seed)
        self._goal = _bytes(self.world.goal_bits())
        self._forbidden = _bytes(self.world.forbidden_bits())
        obs = self._obs()
        info = self._info(obs["action_mask"])
        info.update(
            subgoal_delta=0, success=False, violation=False, invalid_action=False,
            episode_seed=episode_seed,
        )
        return obs, info

    def step(self, action):
        (reward, terminated, truncated, success, violation, invalid, delta, _sat) = (
            self.world.step(int(action))
        )
        obs = self._obs()
        info = self._info(obs["action_mask"])
        info.update(
            subgoal_delta=delta, success=success, violation=violation,
            invalid_action=invalid,
        )
        return obs, float(reward), bool(terminated), bool(truncated), info

    def render(self):
        if self.render_mode != "ansi":
            return None
        held = set(self.world.facts())
        goals = self.world.goal_facts()
        lines = [f"{self.task} seed={self.world.episode_seed} step={self.world.steps}/{self.world.max_steps}"]
        lines.append("state: " + ", ".join(sorted(held)))
        lines.append("goals: " + ", ".join(("[x] " if g in held else "[ ] ") + g for g in goals))
        rules = self.world.constraints()
        if rules:
            lines.append("rules: " + "; ".join(rules))
        return "\n".join(lines)

    # -- Masks and helpers ---------------------------------------------------
    def action_masks(self) -> np.ndarray:
        """Executable-skill mask as bools (the hook sb3-contrib's MaskablePPO uses)."""
        return _bytes(self.world.action_mask()).astype(bool)

    def shield_mask(self) -> np.ndarray:
        """Executable skills that break no hard constraint (1-step shield)."""
        return _bytes(self.world.shield_mask())

    def describe(self) -> str:
        """The current task in natural language."""
        return self.world.describe()

    def snapshot(self) -> SkillWorld:
        """An opaque copy of the current episode; see :meth:`restore`."""
        return self.world.copy()

    def restore(self, snapshot: SkillWorld):
        """Continue from ``snapshot``; returns ``(obs, info)`` like ``reset``."""
        if snapshot.task_name != self.task:
            raise ValueError("snapshot is from a different task family")
        self.world = snapshot.copy()
        self._goal = _bytes(self.world.goal_bits())
        self._forbidden = _bytes(self.world.forbidden_bits())
        obs = self._obs()
        info = self._info(obs["action_mask"])
        info.update(
            subgoal_delta=0, success=False, violation=False, invalid_action=False,
            episode_seed=self.world.episode_seed,
        )
        return obs, info

    def _obs(self) -> dict[str, np.ndarray]:
        w = self.world
        return {
            "state": _bytes(w.state_bits()),
            "goal": self._goal.copy(),
            "forbidden": self._forbidden.copy(),
            "action_mask": _bytes(w.action_mask()),
            "time": np.array([w.steps / w.max_steps], dtype=np.float32),
        }

    def _info(self, action_mask: np.ndarray) -> dict[str, Any]:
        w = self.world
        return {
            "action_mask": action_mask.copy(),
            "shield_mask": _bytes(w.shield_mask()),
            "goals_satisfied": w.goals_satisfied,
            "goals_total": w.goals_total,
            "steps": w.steps,
        }
