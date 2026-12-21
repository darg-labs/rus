# Environment contract: `Rus/*-v0`

This page specifies the rus reinforcement-learning environments. They are
implemented in [`crates/rus-skillworld`](../crates/rus-skillworld) (the world,
in Rust) and [`crates/rus-gym`](../crates/rus-gym) (PyO3 bindings and the
`rus_gym` Python package). Everything below is read from that code, and file
references point at the definitions.

- [Task](#task)
- [Environment IDs](#environment-ids)
- [Where the world model comes from](#where-the-world-model-comes-from)
- [Observation space](#observation-space)
- [Action space and masking](#action-space-and-masking)
- [Reward](#reward)
- [Episode end: termination and truncation](#episode-end-termination-and-truncation)
- [`info` keys](#info-keys)
- [Task generation](#task-generation)
- [Seed splits](#seed-splits)
- [Seeding and determinism](#seeding-and-determinism)
- [Snapshots and the planner](#snapshots-and-the-planner)
- [Isolation and safety](#isolation-and-safety)
- [Known limitations](#known-limitations)
- [Future work: a physics backend](#future-work-a-physics-backend)

## Task

A robot, or a fleet of robots, must reach a symbolic goal by executing
**skills**: `pickup`, `putdown`, `stack` and `unstack` for a one-armed
manipulator, or `move`, `load` and `unload` for warehouse robots. One
environment step is one ground skill, such as `stack(a,b)` or
`move(r1,depot,c)`. After every step the symbolic layer checks three things
exactly, by set inclusion over ground facts:

1. **Preconditions.** If the skill cannot execute, nothing changes.
2. **Subgoals.** It counts how many of the goal facts hold now.
3. **Hard constraints.** It checks whether a forbidden fact has become true.

The reward is computed from those checks only. No model, heuristic or learned
component judges an episode.

This is the shape of an LLM or VLA planner that drives symbolic skills: the
policy proposes skills, and the world verifies each subgoal. The same world is
usable from a classical RL agent, because the observation is a fixed-size bit
vector and the actions are masked.

## Environment IDs

`import rus_gym` registers one Gymnasium ID per task family
([`task.rs::registered_specs`](../crates/rus-skillworld/src/task.rs),
[`rus_gym/__init__.py`](../crates/rus-gym/python/rus_gym/__init__.py)):

| ID | Domain | Objects | Fluents / skills | Hard rules | Step budget | Role | What it tests |
|---|---|---|---|---|---|---|---|
| `Rus/Blocks3-v0` | blocksworld | 3 blocks | 16 / 18 | none | 20 | easy | Sequencing pick/place skills toward a full goal configuration. Goals may need to be temporarily undone (Sussman-anomaly cases). |
| `Rus/Blocks5-v0` | blocksworld | 5 blocks | 36 / 50 | none | 40 | medium | The same at a size where undirected exploration almost never succeeds. |
| `Rus/Warehouse-v0` | warehouse | 2 robots, 4 locations, 3 packages | 28 / 72 | none | 30 | medium | Navigate/pick/place with two robots of capacity 1. Choosing and sequencing robots is part of the problem, and subgoal reward is sparse (it comes only from `unload`). |
| `Rus/WarehouseSafe-v0` | warehouse | 3 robots, 5 locations, 4 packages | 50 / 180 | 2 per task | 40 | hard | The same plus two hard rules on two different robots ("robot r never carries", "robot r never enters location l"). The rules are visible in the observation, and breaking one ends the episode. |

**Hard band** (`task.rs::hard_specs`, `rus_gym.HARD_ENV_IDS`): new IDs that
open headroom above the scripted procedures; same contract and seed splits.

| ID | Domain | Objects | Fluents / skills | Hard rules | Step budget | What it tests |
|---|---|---|---|---|---|---|
| `Rus/Blocks8-v0` | blocksworld | 8 blocks | 81 / 128 | none | 40 | Blocks at a size where random never finishes. |
| `Rus/WarehouseGrid-v0` | warehouse on a 2 × 4 grid | 2 robots, 8 cells, 5 packages | 68 / 200 | none | 60 | `move` only between adjacent cells, so robot choice and delivery order change plan length. Not covered by the GROUND ASP domain, which has no map. |
| `Rus/WarehouseRelay-v0` | warehouse | 4 robots, 6 locations, 4 packages | 68 / 312 | 8 per task (2 per robot) | 40 | Every robot is barred from two non-depot locations, so no robot is unconstrained and some deliveries need a hand-off. |

**Held-out** (`task.rs::heldout_specs`, `rus_gym.HELDOUT_ENV_IDS`):

| ID | Domain | Objects | Fluents / skills | Hard rules | Step budget | What it tests |
|---|---|---|---|---|---|---|
| `Rus/Blocks5Hold-v0` | blocksworld | 5 blocks | 36 / 50 | 2 `NeverHold` | 40 | A rule type no other ID uses. Generated only for sealed seeds; see [Seed splits](#seed-splits). |

The step budget is the `max_steps` of the task family. Measured difficulty for
random, greedy, scripted and optimal policies is in
[`baselines.md`](baselines.md). Use those numbers, not the labels, to judge
difficulty.

**Versioning.** `-v0` is bumped whenever a change would alter trajectories for
a fixed seed and action sequence: task generation, the fluent or skill order,
the transition model, the reward or the budgets. Four pinned trajectory digests
in [`tests/test_env.py`](../crates/rus-gym/python/tests/test_env.py)
(`test_golden_trajectory`) fail on any such change.

## Where the world model comes from

The two domains are the GROUND benchmark domains in
[`crates/rus-bench/src/domains.rs`](../crates/rus-bench/src/domains.rs). They
are written there as answer-set programs and solved and validated with Clingo
by `rus-asp`. Each ASP action rule is a STRIPS operator with preconditions
(`:- occurs(A,T), not holds(F,T)`), add effects (`holds(F,T+1)`) and delete
effects (`-holds(F,T+1)`) under inertia. `rus-skillworld` compiles every
ground skill into three bit masks (`pre`, `add`, `del`) over the ground fluents
([`universe.rs`](../crates/rus-skillworld/src/universe.rs),
`Universe::operator`). A step is

```
applicable(s, a) = (s & pre[a]) == pre[a]
next(s, a)       = (s & ~del[a]) | add[a]
```

The environment executes one skill per step. The ASP warehouse domain also
allows concurrent actions (one per robot per time step); a sequential plan is a
special case of that and is valid under the same rules.

**Conformance with Clingo.**
[`crates/rus-skillworld/tests/asp_conformance.rs`](../crates/rus-skillworld/tests/asp_conformance.rs)
compares the native verdict on a plan with `rus_asp::AspSolver::validate_plan`,
which pins the plan into the ASP domain and asks Clingo. The two verdicts must
agree on all three layers (executable, goals achieved, constraints satisfied)
for:

- the 17 GROUND gold tasks (`rus_bench::tasks::all_tasks`), solved by the native
  planner with their constraints and, for constrained tasks, without them;
- 64 plans on generated tasks from every family: random walks, some with
  inapplicable skills, and random prefixes completed by the planner.

The `skillworld-asp` CI job runs this test with Clingo installed and
`RUS_REQUIRE_CLINGO=1`.

## Observation space

```python
Dict({
    "state":       MultiBinary(F),                 # fluents that hold now
    "goal":        MultiBinary(F),                 # goal fluents (fixed in an episode)
    "forbidden":   MultiBinary(F),                 # fluents the hard rules forbid (fixed)
    "action_mask": MultiBinary(A),                 # executable skills
    "time":        Box(0, 1, shape=(1,), float32), # steps taken / step budget
})
```

`F` and `A` are the numbers of ground fluents and skills in the ID table. Bit
`i` of `state`, `goal` and `forbidden` is fluent `env.unwrapped.fluent_names[i]`,
in ASP spelling. The order is:

- **blocksworld**: `on(x,y)` for every ordered pair `x != y`, then `ontable(x)`,
  `clear(x)` and `holding(x)` for every block, then `handempty`;
- **warehouse**: `at(r,l)`, `pkgat(p,l)`, `carrying(r,p)`, `free(r)`.

Objects are in name order (`a, b, ...`; `r1, r2, ...`; `depot, a, b, ...`;
`p1, p2, ...`). The observation is the complete state of the episode (with
`time` it is Markov, including the budget). There are no hidden variables.

**Text.** `env.unwrapped.describe()` renders the task in English with ASP
facts: the initial state, the goals, the hard rules and the budget.
`render_mode="ansi"` shows the current state and a check mark per goal.
`env.unwrapped.world.facts()`, `goal_facts()`, `forbidden_facts()`,
`constraints()` and `constraints_asp()` return the same information as lists
of strings, for text or tool interfaces.

## Action space and masking

`Discrete(A)`. Action `i` is the ground skill `env.unwrapped.action_names[i]`.
The order is:

- **blocksworld**: `pickup(x)`, `putdown(x)`, `stack(x,y)`, `unstack(x,y)`;
- **warehouse**: `move(r,x,y)` (`x != y`), `load(r,p,x)`, `unload(r,p,x)`.

`env.unwrapped.world.action_index("stack(a,b)")` maps a name to its index.

| Mask | Where | Meaning |
|---|---|---|
| action mask | `obs["action_mask"]`, `info["action_mask"]`, `env.unwrapped.action_masks()` (bool; the hook sb3-contrib's `MaskablePPO` uses) | preconditions hold |
| shield mask | `info["shield_mask"]`, `env.unwrapped.shield_mask()` | preconditions hold and the successor contains no forbidden fluent |

The shield mask is a one-step shield in the sense of `rus-rl`. On tasks without
hard rules it equals the action mask. In these domains every rule forbids a
fact in every state, and every `WarehouseSafe` task leaves one robot
unconstrained. A shielded policy therefore never reaches a state with no safe
action.

**Unmasked actions are not errors.** A skill whose preconditions do not hold
leaves the state unchanged. It costs a step, and `info["invalid_action"]` is
`True`.

## Reward

Computed in [`world.rs::World::step`](../crates/rus-skillworld/src/world.rs).
Let `G` be the set of goal fluents and `Φ(s) = |{g ∈ G : g holds in s}|`. The
reward for a step from `s` to `s'` is

```
r = (Φ(s') − Φ(s)) / |G|  −  0.01  +  1.0 · success(s')  −  1.0 · violation(s')
```

- `success(s')`: every goal fluent holds in `s'` and no forbidden fluent does.
- `violation(s')`: some forbidden fluent holds in `s'`.
- `0.01` (`STEP_COST`), `1.0` (`SUCCESS_BONUS`) and `1.0`
  (`VIOLATION_PENALTY`) are exported by `rus_gym`.
- A step that undoes a goal fact gets a negative subgoal term. Blocks-world
  goals sometimes have to be undone, so a policy that only collects subgoals
  greedily can get stuck.

Every term is an exact set check on the state. Nothing is learned, sampled or
model-judged.

Consequences:

- The subgoal term telescopes. Over a successful episode of `L` steps the
  return is `(|G| − Φ(s₀))/|G| − 0.01·L + 1`. The shortest constraint-respecting
  plan therefore maximises the return, so the BFS planner
  ([below](#snapshots-and-the-planner)) is an exact upper bound. This is tested
  in `world.rs` and `test_reward_semantics`.
- An episode that hits the budget without success returns
  `(Φ(s_T) − Φ(s₀))/|G| − 0.01·T`.
- A violation ends the episode with at most `−1` on that step.

For benchmarks, report the success rate, violation rate and plan length
relative to optimal, not only the return ([`baselines.md`](baselines.md)).

## Episode end: termination and truncation

- `terminated=True` on **success** (all goals hold) or **violation** (a
  forbidden fact holds). Both are properties of the state, and the episode
  cannot continue meaningfully after either.
- `truncated=True` when the step budget (`max_steps` in the ID table) is used
  up without termination. The budget is an episode limit, not part of the
  goal, so it is truncation. `obs["time"]` exposes it.
- Invalid (unmasked) actions count toward the budget.
- Calling `step` after the episode has ended raises `RuntimeError`.
- The environment applies the budget itself. The IDs are registered without
  `max_episode_steps`, so Gymnasium adds no second `TimeLimit`.

Time is the step count: one skill takes one step, whatever it does.

## `info` keys

Returned by `reset`, `step` and `restore`:

| Key | Meaning |
|---|---|
| `action_mask`, `shield_mask` | int8 masks (see above) |
| `goals_satisfied`, `goals_total` | `Φ(s)` and `|G|` |
| `steps` | steps taken in this episode |
| `subgoal_delta` | `Φ(s') − Φ(s)` for the last step (0 after reset) |
| `success`, `violation` | as in the reward (False after reset) |
| `invalid_action` | the last action's preconditions did not hold (False after reset) |
| `episode_seed` | the task seed of this episode (reset and restore) |

## Task generation

`reset(seed=s)` generates task `s` of the family
([`task.rs::TaskSpec::generate`](../crates/rus-skillworld/src/task.rs)) with
SplitMix64 seeded by `s`.

- **Blocks.** The initial and goal configurations are random towers: a random
  permutation of the blocks, cut into towers by a fair coin between
  neighbours. The goal is every block's `on(x,y)` or `ontable(x)` fact in the
  goal configuration (`|G|` = number of blocks). The goal is resampled until it
  does not already hold. Some goal facts may hold initially (`Φ(s₀) > 0`).
- **Warehouse.** Robots and packages start at uniform random locations, and
  every package must reach a uniform random *other* location (`|G|` = number
  of packages, `Φ(s₀) = 0`). For `WarehouseSafe`, two distinct robots, chosen
  by a random shuffle, each get one rule. With probability ½ it is "never
  carries any package" (forbids `carrying(r,*)`); otherwise it is "never
  enters location l" (forbids `at(r,l)`), with `l` uniform among the
  locations the robot does not start in. The third robot is unconstrained, so every task is solvable: that robot can make every delivery alone, within the budget (4 skills per package). The `task.rs` tests check for seeds 0–199 that no task starts in violation or with its goal already met, and the planner solves every benchmark seed.

The universe (objects, fluents, skills) is the same for every seed, so the
spaces are fixed per ID. Seeds give a practically unlimited, reproducible
stream of tasks. The benchmark seeds are 1000–1029
([`baselines.md`](baselines.md)) and are sealed; see
[Seed splits](#seed-splits).

## Seed splits

The seeds are split by use, and the splits are disjoint
([`crates/rus-gym/python/rus_gym/seeds.py`](../crates/rus-gym/python/rus_gym/seeds.py)):

| split | seeds | use |
|---|---|---|
| `DEV` | 0–999 | development: tests, examples, heuristic design, debugging, training |
| `BENCHMARK` | 1000–1029 | **sealed**: only `benchmark.py` runs these, to produce the committed results |
| `RESERVED` | 1030–1999 | **sealed** and never run: held back for a future benchmark version |
| `SELECTION` | 2000–2999 | validation for learners: checkpoint, hyper-parameter and prompt selection |

- **The guard.** [`test_sealed_seeds.py`](../crates/rus-gym/python/tests/test_sealed_seeds.py) parses every module of
  the package, every test and every example, and fails if any of them other
  than `benchmark.py` contains an integer literal in 1000–1999 or names the
  sealed splits. It also checks that `benchmark.py`'s default seeds are exactly
  `BENCHMARK`.
- **For training and selection code.** Draw seeds with `seeds.dev_seeds(n)` and
  `seeds.selection_seeds(n)`, or pass them through `seeds.check_not_sealed()`;
  all three raise `SealedSeedError` on a sealed seed.
- **Unseeded resets** draw the episode seed uniformly from [0, 2^63 − 1), so
  the chance that one lands in the sealed range is about 1e-16 per episode.
  Pass explicit `DEV` seeds to rule it out.
- **Held-out generator setting.** `Rus/Blocks5Hold-v0` (the `NeverHold`
  rule) is generated only for sealed seeds: `reset` raises `ValueError` for
  any seed outside 1000–1999, including an unseeded reset.
  [`test_bands.py`](../crates/rus-gym/python/tests/test_bands.py) checks the
  refusal on dev and selection seeds and fails if any development file other
  than `benchmark.py` and the package registration names the family. The
  other IDs' sealed seeds still come from the same generators as their
  development seeds.

## Seeding and determinism

- **Explicit seeds.** `reset(seed=s)` always generates task `s`, independent of
  what came before.
- **Unseeded resets.** `reset()` with no seed draws the task seed from the
  environment's `np_random`, which Gymnasium seeds on the last explicit
  `reset(seed=...)`. A run is therefore reproducible from its first seed.
  `info["episode_seed"]` records the seed used.
- **What is byte-identical.** Given the same build, ID, seed and action
  sequence, the observations, rewards, `info`, masks, descriptions and planner
  output are identical. This holds within a process, across fresh environment
  instances, across processes, and across snapshot/restore. Task generation and
  the transition model use integer arithmetic only. The only floating-point
  values are the reward (a few IEEE-754 additions of exact constants and one
  division by `|G|`) and `obs["time"]`. There is no wall clock, threading,
  hashing order, network or GPU anywhere in an episode; the planner's
  `HashMap` is only a visited set, and its expansion order is the skill order.
  This is tested by:
  - `test_same_seed_same_trajectory`: two runs with invalid actions and
    resets give identical trajectory digests;
  - `test_golden_trajectory`: one pinned SHA-256 digest per ID. The action
    sequence comes from a pure-Python generator, so the digest does not depend
    on NumPy's random streams;
  - `test_snapshot_restore_replays_exactly`;
  - `task.rs` / `world.rs` unit tests: generation determinism and invariants,
    and the exact-return identity above.
- **Across platforms and versions.** CI runs Linux x86-64 with Python 3.10 and
  3.13. Other platforms are not tested. Nothing in the world depends on
  platform-specific maths, so we expect, but have not verified, identical
  results elsewhere. Across versions of rus, determinism holds within one
  `-vN`.
- **Not covered.** Learning runs (PyTorch kernels, thread counts) and the
  wall-clock speed of the planner.

## Snapshots and the planner

The world is a few integers, so cloning it is cheap and exact.

| Method | Effect |
|---|---|
| `env.unwrapped.snapshot()` | an independent copy of the episode (`SkillWorld`) |
| `env.unwrapped.restore(snap)` | continue from the copy; returns `(obs, info)` |
| `env.unwrapped.world.copy()` / `copy.copy(world)` | the same, on the native object |
| `env.unwrapped.world.shortest_plan()` | a shortest constraint-respecting plan (action indices) from the current state, by breadth-first search over the exact model, or `None`. Ignores the remaining budget. |

The planner ([`plan.rs`](../crates/rus-skillworld/src/plan.rs)) expands skills
in index order, so its plan is deterministic. With the telescoping reward it is
an exact upper bound on return, and the `planner` baseline is that bound.

## Isolation and safety

The environment is in-process: a compiled Rust extension and pure Python. It
does no file or network I/O and runs no subprocesses, and nothing an agent
submits is executed. Actions are integers. The text helpers return strings and
do not parse agent text. Safe to run untrusted policies in-process, as far as
the environment is concerned.

The Clingo conformance test (Rust, CI only) runs the `clingo` executable as a
subprocess on programs generated from the domains. It is not part of the
environment.

"Hard constraints" and "violations" here are symbolic rules in a toy world.
They are a benchmark for constraint following, not a safety case for a real
robot. Do not use these results as evidence about physical safety.

## Known limitations

- **No physics.** Skills succeed or fail only on their symbolic preconditions,
  and every skill takes one step. There is no geometry, timing, grasp failure
  or noise. Navigation is a direct `move` between any two locations at unit
  cost, except on `WarehouseGrid`, where it is one grid cell per `move`.
- **Sequential.** One skill per step, even in the warehouse, where the ASP
  domain allows concurrent robot actions. Makespan is not modelled.
- **Centralised control.** One policy commands every robot (the planner's
  view), so there is no PettingZoo `ParallelEnv`. A per-robot multi-agent
  variant with joint concurrent steps would need the concurrent ASP semantics
  and is future work.
- **Fixed universes.** The object counts are fixed per ID, so policies do not
  transfer across sizes without re-encoding. At most 128 ground fluents per
  universe (`u128` state).
- **Fully observed.** No ID, including the hard band, has partial
  observability yet.
- **The scripted baseline is strong.** On the v0 families a hand-written
  procedure is optimal or within 6% of optimal; on the hard band it is 1–9%
  longer than optimal and still always succeeds; see
  [`baselines.md`](baselines.md).
- **Rule templates.** `NeverCarry` and `NeverEnter` in the warehouse IDs;
  `NeverHold` only in the held-out `Blocks5Hold`.

## Future work: a physics backend

The symbolic layer is designed to sit *above* a physics simulator, not to
replace one. A MuJoCo (or MuJoCo Warp) backend, both Apache-2.0, would add:

- **Skills as controllers.** `pick`/`place`/`navigate` become parameterised
  motion primitives or learned low-level policies with real success and
  failure. A skill's outcome is then observed, not assumed, and a failed grasp
  leaves the symbolic state unchanged.
- **Grounding.** The symbolic state is computed from the physical one, for
  example `on(a,b)` from poses and contacts, and `at(r,l)` from the robot
  base. The subgoal checks stay exact functions of that state.
- **Duration and cost.** Skill durations and energy, so return can reflect
  makespan rather than skill count.
- **Observations for VLAs.** Images and proprioception beside the symbolic
  vector, so a VLA can propose skills from pixels while the reward stays
  verified.

The contract on this page (skills as actions, exact subgoal and rule checks,
telescoping reward) would carry over unchanged. Because physics brings
stochasticity and platform-dependent floating point, a physics ID would get its
own name and a weaker determinism statement. This v0 deliberately ships
without it.
