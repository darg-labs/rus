"""Baseline policies for the ``Rus/*`` environments.

Every policy has ``reset(env, seed)`` and ``act(env, obs, info) -> int``, where
``env`` is the unwrapped :class:`~rus_gym.env.SkillWorldEnv`. None of them
learn. They read the world through its public API (masks, facts, copies).

- ``random``: uniform over executable skills (``info["action_mask"]``).
- ``random_shielded``: uniform over ``info["shield_mask"]`` (executable and
  breaks no hard constraint).
- ``greedy`` / ``greedy_shielded``: one-step lookahead on the world's own
  subgoal check. Takes the skill that leaves the most goal fluents true; ties
  are broken at random. Domain-independent.
- ``scripted``: a domain-specific procedure that reads the constraints from the
  observation and never breaks them. Blocks world uses the classic
  "unstack-stack" method: move a misplaced block straight to its final place
  when it can go there, otherwise put a misplaced block on the table. The
  warehouse delivers one package at a time with a robot that may legally do
  the job, preferring the robot nearest the package (on the fully connected
  v0 maps: one already there), and moves along shortest paths on
  ``Rus/WarehouseGrid-v0``. When no robot may do the
  whole delivery (``Rus/WarehouseRelay-v0``, where every robot is barred from
  some locations), a robot that may reach the package carries it to the depot
  and another robot finishes the delivery from there.
- ``scripted_blind``: the warehouse procedure without reading the constraints
  (a constraint-blind ablation; the same as ``scripted`` on tasks without them).
- ``planner``: breadth-first search over the exact transition model at reset,
  then follows the plan. An optimal, constraint-respecting upper bound. It
  needs the world's model and a copy of the state.
- ``ppo``: a learned policy, the MaskablePPO model for the task trained and
  selected by ``train_ppo.py`` (``<model_dir>/<Task>.zip``); deterministic
  actions under ``env.action_masks()``. Needs ``sb3-contrib`` and ``torch``,
  which are not dependencies of ``rus-gym``.
"""

from __future__ import annotations

import numpy as np


def _parse(fact: str) -> tuple[str, tuple[str, ...]]:
    if "(" not in fact:
        return fact, ()
    name, rest = fact.split("(", 1)
    return name, tuple(rest[:-1].split(","))


class Policy:
    name = "policy"

    def reset(self, env, seed: int) -> None:
        self.rng = np.random.default_rng(seed)

    def act(self, env, obs, info) -> int:  # pragma: no cover - interface
        raise NotImplementedError


class RandomPolicy(Policy):
    def __init__(self, shielded: bool = False):
        self.mask_key = "shield_mask" if shielded else "action_mask"
        self.name = "random_shielded" if shielded else "random"

    def act(self, env, obs, info) -> int:
        valid = np.flatnonzero(info[self.mask_key])
        if len(valid) == 0:  # only possible for the shield in a dead end
            valid = np.flatnonzero(info["action_mask"])
        return int(self.rng.choice(valid))


class GreedyPolicy(Policy):
    def __init__(self, shielded: bool = False):
        self.mask_key = "shield_mask" if shielded else "action_mask"
        self.name = "greedy_shielded" if shielded else "greedy"

    def act(self, env, obs, info) -> int:
        valid = np.flatnonzero(info[self.mask_key])
        if len(valid) == 0:
            valid = np.flatnonzero(info["action_mask"])
        scores = []
        for a in valid:
            w = env.world.copy()
            w.step(int(a))
            scores.append(w.goals_satisfied)
        scores = np.asarray(scores)
        best = valid[scores == scores.max()]
        return int(self.rng.choice(best))


class ScriptedPolicy(Policy):
    def __init__(self, constraint_aware: bool = True):
        self.aware = constraint_aware
        self.name = "scripted" if constraint_aware else "scripted_blind"

    def act(self, env, obs, info) -> int:
        w = env.world
        name = self._blocks(w) if w.domain == "blocksworld" else self._warehouse(w)
        a = w.action_index(name)
        assert a is not None, name
        return a

    # Blocks world: the unstack-stack method.
    @staticmethod
    def _blocks(w) -> str:
        on, table, clear, holding = {}, set(), set(), None
        for f in w.facts():
            n, args = _parse(f)
            if n == "on":
                on[args[0]] = args[1]
            elif n == "ontable":
                table.add(args[0])
            elif n == "clear":
                clear.add(args[0])
            elif n == "holding":
                holding = args[0]
        goal_on, goal_table = {}, set()
        for f in w.goal_facts():
            n, args = _parse(f)
            if n == "on":
                goal_on[args[0]] = args[1]
            elif n == "ontable":
                goal_table.add(args[0])

        memo: dict[str, bool] = {}

        def placed(x: str) -> bool:
            # x and everything under it are in their goal positions.
            if x not in memo:
                if x in goal_table:
                    memo[x] = x in table
                elif x in goal_on:
                    memo[x] = on.get(x) == goal_on[x] and placed(goal_on[x])
                else:
                    memo[x] = True
            return memo[x]

        def target_ready(x: str) -> bool:
            if x in goal_table:
                return True
            y = goal_on.get(x)
            return y is not None and y in clear and placed(y)

        if holding is not None:
            if holding in goal_on and target_ready(holding):
                return f"stack({holding},{goal_on[holding]})"
            return f"putdown({holding})"

        def take(x: str) -> str:
            return f"pickup({x})" if x in table else f"unstack({x},{on[x]})"

        misplaced = sorted(x for x in clear if not placed(x))
        for x in misplaced:
            if target_ready(x) and not (x in goal_table and x in table):
                return take(x)
        for x in misplaced:
            if x not in table:
                return take(x)
        raise RuntimeError("scripted blocks policy is stuck (goal already reached?)")

    # Warehouse: one delivery at a time.
    def _warehouse(self, w) -> str:
        at, pkgat, carrying = {}, {}, {}
        for f in w.facts():
            n, args = _parse(f)
            if n == "at":
                at[args[0]] = args[1]
            elif n == "pkgat":
                pkgat[args[0]] = args[1]
            elif n == "carrying":
                carrying[args[0]] = args[1]
        goal = {}
        for f in w.goal_facts():
            _, args = _parse(f)
            goal[args[0]] = args[1]
        forbidden = set(w.forbidden_facts()) if self.aware else set()
        robots = dict(w.objects)["robot"]
        packages = dict(w.objects)["package"]

        depot = dict(w.objects)["location"][0]
        dist, hop = _routes(w)

        def can(r: str, *facts: str) -> bool:
            return not set(facts) & forbidden

        for r in robots:  # finish the delivery (or relay leg) in progress
            if r in carrying:
                p = carrying[r]
                # Hand-off: a robot barred from the goal drops the package at
                # the depot for another robot to finish.
                dest = goal[p] if can(r, f"at({r},{goal[p]})") else depot
                if at[r] == dest:
                    return f"unload({r},{p},{at[r]})"
                return f"move({r},{at[r]},{hop[at[r], dest]})"

        for p in packages:
            if p not in pkgat or pkgat[p] == goal[p]:
                continue
            loc = pkgat[p]

            def allowed(r: str, *locs: str) -> bool:
                return can(r, f"carrying({r},{p})", *(f"at({r},{x})" for x in locs))

            cands = [r for r in robots if allowed(r, loc, goal[p])]
            if not cands:
                # No robot may do the whole delivery (every robot is barred
                # somewhere): one that may enter the package's location takes
                # it to the depot.
                cands = [r for r in robots if allowed(r, loc, depot)]
            r = min(cands, key=lambda r: dist[at[r], loc])  # nearest; ties: first
            if at[r] == loc:
                return f"load({r},{p},{loc})"
            return f"move({r},{at[r]},{hop[at[r], loc]})"
        raise RuntimeError("scripted warehouse policy is stuck (goal already reached?)")


def _routes(w) -> tuple[dict, dict]:
    """All-pairs path length and first hop over the move graph (BFS).

    On the fully connected v0 warehouses every other location is one move
    away; on ``Rus/WarehouseGrid-v0`` only adjacent cells are linked.
    """
    locs = dict(w.objects)["location"]
    robot = dict(w.objects)["robot"][0]
    nbrs = {x: [] for x in locs}
    for name in w.action_names:
        n, args = _parse(name)
        if n == "move" and args[0] == robot:
            nbrs[args[1]].append(args[2])
    dist, hop = {}, {}
    for src in locs:
        dist[src, src] = 0
        frontier = [(y, y) for y in nbrs[src]]
        for y, _ in frontier:
            dist[src, y], hop[src, y] = 1, y
        while frontier:
            nxt = []
            for x, first in frontier:
                for y in nbrs[x]:
                    if (src, y) not in dist:
                        dist[src, y], hop[src, y] = dist[src, x] + 1, first
                        nxt.append((y, first))
            frontier = nxt
    return dist, hop


class PlannerPolicy(Policy):
    name = "planner"

    def reset(self, env, seed: int) -> None:
        super().reset(env, seed)
        plan = env.world.shortest_plan()
        if plan is None:
            raise RuntimeError("no constraint-respecting plan exists")
        self.plan = list(plan)

    def act(self, env, obs, info) -> int:
        return self.plan.pop(0)


class PPOPolicy(Policy):
    """A trained MaskablePPO model, one per task (see ``train_ppo.py``)."""

    name = "ppo"
    _cache: dict = {}

    def __init__(self, model_dir):
        self.model_dir = model_dir

    def reset(self, env, seed: int) -> None:
        super().reset(env, seed)
        from pathlib import Path

        path = Path(self.model_dir) / f"{env.task}.zip"
        if path not in PPOPolicy._cache:
            from sb3_contrib import MaskablePPO

            PPOPolicy._cache[path] = MaskablePPO.load(path, device="cpu")
        self.model = PPOPolicy._cache[path]

    def act(self, env, obs, info) -> int:
        a, _ = self.model.predict(obs, action_masks=env.action_masks(), deterministic=True)
        return int(a)


def make_policy(name: str, **kw) -> Policy:
    """Build a baseline policy by name (``ppo`` needs ``model_dir=``)."""
    if name == "ppo":
        return PPOPolicy(**kw)
    table = {
        "random": lambda: RandomPolicy(False),
        "random_shielded": lambda: RandomPolicy(True),
        "greedy": lambda: GreedyPolicy(False),
        "greedy_shielded": lambda: GreedyPolicy(True),
        "scripted": lambda: ScriptedPolicy(True),
        "scripted_blind": lambda: ScriptedPolicy(False),
        "planner": PlannerPolicy,
    }
    if name not in table:
        raise ValueError(f"unknown policy {name!r}; known: {sorted(table)}")
    return table[name]()


# The non-learning baselines (``ppo`` needs a trained model; see make_policy).
POLICIES = [
    "random", "random_shielded", "greedy", "greedy_shielded",
    "scripted", "scripted_blind", "planner",
]
