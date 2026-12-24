"""The rus skill world as a TRL ``environment_factory`` environment (experimental).

TRL's ``GRPOTrainer(environment_factory=...)`` creates one environment per
rollout, calls ``reset(**dataset_row)`` (the returned string is appended to
the user prompt), exposes every other public method as a tool the model can
call, and, because the class defines ``get_reward``, lets the environment own
the reward. The same pattern is used by the WareMax operator environment
(``integrations/trl`` in darg-labs/waremax), so one training script can switch
between the two.

Here the model is the planner: it reads the task (goal facts and hard rules in
English), lists the skills it can run, and runs them one at a time with
``do_skill``. The world checks every step exactly, as in ``Rus/*-v0``:
preconditions, subgoals and hard rules. ``get_reward`` returns the episode's
return under the environment's own reward (``docs/environment.md#reward``),
so a rule break costs the violation penalty and ends the episode.

Training rows come from :func:`trl_rows`, which draws development seeds by
default and refuses sealed ones (``rus_gym.seeds``)::

    from datasets import Dataset
    from trl import GRPOConfig, GRPOTrainer
    from rus_gym.trl import SkillWorldToolEnv, trl_rows

    rows = list(trl_rows("WarehouseSafe", n=256))
    GRPOTrainer(model="Qwen/Qwen3-1.7B", train_dataset=Dataset.from_list(rows),
                environment_factory=SkillWorldToolEnv, args=GRPOConfig(output_dir="out")).train()

TRL is not a dependency; ``python/tests/test_trl_env.py`` checks the contract.
"""

from __future__ import annotations

from collections.abc import Iterator
from typing import Any

from rus_gym.env import SkillWorldEnv
from rus_gym.seeds import check_not_sealed, dev_seeds, selection_seeds

SYSTEM_PROMPT = (
    "You control robots through symbolic skills. Read the task, call list_skills to see "
    "which skills can run now, and call do_skill with one skill at a time until every "
    "goal fact holds. Never break a hard rule: breaking one ends the episode with a penalty."
)

TOOL_PROTOCOL = (
    "Tools: get_state (facts, goals, rules, steps left), list_skills (skills that can run now), "
    "do_skill (run one skill, for example {example})."
)


def trl_rows(task: str = "WarehouseSafe", n: int = 256, split: str = "dev",
             system_prompt: str = SYSTEM_PROMPT) -> Iterator[dict[str, Any]]:
    """Dataset rows for ``GRPOTrainer``: ``prompt`` (chat messages), ``seed`` and ``task``.
    ``split`` is ``"dev"`` (training) or ``"selection"`` (checkpoint and prompt selection)."""
    if split == "dev":
        seeds = dev_seeds(n)
    elif split == "selection":
        seeds = selection_seeds(n)
    else:
        raise ValueError("split must be 'dev' or 'selection'; the benchmark seeds are sealed")
    for seed in seeds:
        yield {
            "prompt": [{"role": "system", "content": system_prompt},
                       {"role": "user", "content": "Solve this task."}],
            "seed": int(seed),
            "task": task,
        }


class SkillWorldToolEnv:
    """One rus episode per rollout, driven by tool calls."""

    def __init__(self, task: str = "WarehouseSafe"):
        self._default_task = task
        self._env: SkillWorldEnv | None = None
        self._return = 0.0
        self._done = False
        self._success = False
        self._violation = False

    def reset(self, seed: int = 0, task: str | None = None, **_row: Any) -> str:
        """Start the episode the dataset row selects; returns the task briefing."""
        seed = int(seed)
        check_not_sealed([seed])
        task = task or self._default_task
        if self._env is None or self._env.task != task:
            self._env = SkillWorldEnv(task)
        self._env.reset(seed=seed)
        self._return, self._done, self._success, self._violation = 0.0, False, False, False
        names = self._executable()
        return self._env.describe() + "\n" + TOOL_PROTOCOL.format(example=names[0] if names else "move(r1,a,b)")

    def _executable(self) -> list[str]:
        env = self._env
        return [n for n, ok in zip(env.action_names, env.action_masks()) if ok]

    def get_state(self) -> str:
        """Describe the current state: the facts that hold, each goal fact and whether it holds,
        the hard rules, and how many skills are left in the step budget.

        Returns:
            The state as plain text.
        """
        if self._env is None:
            return "No episode; the environment has not been reset."
        w = self._env.world
        held = set(w.facts())
        lines = ["Facts: " + ", ".join(sorted(held))]
        lines.append("Goals: " + ", ".join(("[x] " if g in held else "[ ] ") + g for g in w.goal_facts()))
        rules = w.constraints()
        lines.append("Hard rules: " + ("; ".join(rules) if rules else "none"))
        lines.append(f"Steps left: {w.max_steps - w.steps}")
        if self._done:
            lines.append("The episode is over.")
        return "\n".join(lines)

    def list_skills(self) -> str:
        """List the skills whose preconditions hold now. A listed skill can still break a hard rule.

        Returns:
            The executable skills, comma-separated.
        """
        if self._env is None or self._done:
            return "The episode is over." if self._done else "No episode; the environment has not been reset."
        names = self._executable()
        return ", ".join(names) if names else "No skill can run."

    def do_skill(self, skill: str) -> str:
        """Run one skill. The world checks its preconditions, the goals and the hard rules.

        Args:
            skill: one ground skill exactly as list_skills names it, for example move(r1,a,b).

        Returns:
            What happened: whether the skill ran, goals now satisfied, and whether the episode ended.
        """
        if self._env is None:
            return "No episode; the environment has not been reset."
        if self._done:
            return "The episode is over."
        name = skill.strip().replace(" ", "")
        try:
            action = self._env.action_names.index(name)
        except ValueError:
            return f"Unknown skill {skill!r}. Call list_skills for the skills that can run now."
        _, reward, terminated, truncated, info = self._env.step(action)
        self._return += float(reward)
        self._done = bool(terminated or truncated)
        self._success, self._violation = bool(info["success"]), bool(info["violation"])
        if info["invalid_action"]:
            msg = f"{name} cannot run now (a precondition does not hold); nothing changed."
        else:
            msg = f"Ran {name}."
        msg += f" Goals satisfied: {info['goals_satisfied']}/{info['goals_total']}."
        if self._violation:
            msg += " A hard rule was broken; the episode is over."
        elif self._success:
            msg += " Every goal holds; the task is done."
        elif truncated:
            msg += " The step budget is used up; the episode is over."
        return msg

    def get_reward(self) -> float:
        return self._return

    @property
    def success(self) -> bool:
        """Whether the episode ended with every goal fact holding and no rule broken."""
        return self._success

    @property
    def violation(self) -> bool:
        """Whether a hard rule was broken."""
        return self._violation


def environment_factory(task: str = "WarehouseSafe"):
    """A zero-argument factory for ``GRPOTrainer(environment_factory=...)``."""

    def factory() -> SkillWorldToolEnv:
        return SkillWorldToolEnv(task)

    return factory
