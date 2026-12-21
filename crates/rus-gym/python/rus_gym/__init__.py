"""rus: a symbolic skill world whose rewards are checked by the world itself.

Importing this package registers the Gymnasium IDs ``Rus/<Task>-v0``::

    import gymnasium as gym
    import rus_gym  # noqa: F401  (registers the IDs)

    env = gym.make("Rus/Blocks5-v0")

Contents:

- :class:`SkillWorldEnv`: the Gymnasium environment (one step per ground skill).
- :data:`TASKS` / :data:`ENV_IDS`: the v0 task families and their IDs.
- :data:`HARD_TASKS` / :data:`HARD_ENV_IDS`: the hard band (larger universes,
  interacting rules), ordinary seed splits.
- :data:`HELDOUT_TASKS` / :data:`HELDOUT_ENV_IDS`: held-out families, which
  only generate tasks for sealed seeds; only ``benchmark.py`` runs them.
- :class:`SkillWorld`: the native world (reset, step, masks, facts, copy,
  optimal planner).
- :mod:`rus_gym.policies`: the baseline policies used in ``docs/baselines.md``.
"""

from importlib.metadata import PackageNotFoundError, version

import gymnasium as gym

from rus_gym._native import (
    HARD_TASKS,
    HELDOUT_TASKS,
    STEP_COST,
    SUCCESS_BONUS,
    TASKS,
    VIOLATION_PENALTY,
    SkillWorld,
)
from rus_gym.env import SkillWorldEnv

ENV_VERSION = 0


def env_id(task: str) -> str:
    """The registered Gymnasium ID of a task family, e.g. ``Rus/Blocks3-v0``."""
    return f"Rus/{task}-v{ENV_VERSION}"


ENV_IDS = [env_id(t) for t in TASKS]
HARD_ENV_IDS = [env_id(t) for t in HARD_TASKS]
HELDOUT_ENV_IDS = [env_id(t) for t in HELDOUT_TASKS]


def register_envs() -> None:
    """Register every ``Rus/<Task>-v0`` ID (idempotent)."""
    for task in [*TASKS, *HARD_TASKS, *HELDOUT_TASKS]:
        if env_id(task) not in gym.registry:
            gym.register(
                id=env_id(task),
                entry_point="rus_gym.env:SkillWorldEnv",
                kwargs={"task": task},
            )


try:
    __version__ = version("rus-gym")
except PackageNotFoundError:  # running from a source tree
    __version__ = "0.0.0+unknown"

register_envs()

__all__ = [
    "ENV_IDS",
    "ENV_VERSION",
    "HARD_ENV_IDS",
    "HARD_TASKS",
    "HELDOUT_ENV_IDS",
    "HELDOUT_TASKS",
    "STEP_COST",
    "SUCCESS_BONUS",
    "SkillWorld",
    "SkillWorldEnv",
    "TASKS",
    "VIOLATION_PENALTY",
    "env_id",
    "register_envs",
]
