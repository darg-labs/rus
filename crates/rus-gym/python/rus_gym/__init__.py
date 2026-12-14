"""rus: a symbolic skill world whose rewards are checked by the world itself.

Importing this package registers the Gymnasium IDs ``Rus/<Task>-v0``::

    import gymnasium as gym
    import rus_gym  # noqa: F401  (registers the IDs)

    env = gym.make("Rus/Blocks5-v0")

Contents:

- :class:`SkillWorldEnv`: the Gymnasium environment (one step per ground skill).
- :data:`TASKS` / :data:`ENV_IDS`: the task families and their IDs.
- :class:`SkillWorld`: the native world (reset, step, masks, facts, copy,
  optimal planner).
- :mod:`rus_gym.policies`: the baseline policies used in ``docs/baselines.md``.
"""

from importlib.metadata import PackageNotFoundError, version

import gymnasium as gym

from rus_gym._native import STEP_COST, SUCCESS_BONUS, TASKS, VIOLATION_PENALTY, SkillWorld
from rus_gym.env import SkillWorldEnv

ENV_VERSION = 0


def env_id(task: str) -> str:
    """The registered Gymnasium ID of a task family, e.g. ``Rus/Blocks3-v0``."""
    return f"Rus/{task}-v{ENV_VERSION}"


ENV_IDS = [env_id(t) for t in TASKS]


def register_envs() -> None:
    """Register every ``Rus/<Task>-v0`` ID (idempotent)."""
    for task in TASKS:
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
    "STEP_COST",
    "SUCCESS_BONUS",
    "SkillWorld",
    "SkillWorldEnv",
    "TASKS",
    "VIOLATION_PENALTY",
    "env_id",
    "register_envs",
]
