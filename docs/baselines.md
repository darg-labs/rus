# Baselines

Reference results for the `Rus/*-v0` environments: a masked-random policy,
domain-independent and domain-specific heuristics, and an optimal planner,
measured for this release. Every number on this page comes from
[`crates/rus-gym/python/results/baselines_v0.csv`](../crates/rus-gym/python/results/baselines_v0.csv)
(raw, one row per task × policy × seed), and the tables are generated into
[`baselines_v0.md`](../crates/rus-gym/python/results/baselines_v0.md) by
[`benchmark.py`](../crates/rus-gym/python/benchmark.py). The environment
contract is in [`environment.md`](environment.md).

## Summary

Success rate (%), mean ± 95% CI over 30 seeds (1000–1029):

| policy | Blocks3 (easy) | Blocks5 (medium) | Warehouse (medium) | WarehouseSafe (hard) |
|---|---|---|---|---|
| random (masked) | 33.3 ± 17.9 | 3.3 ± 6.8 | 0.0 ± 0.0 | 0.0 ± 0.0 (100% violations) |
| greedy (1-step subgoal lookahead) | 73.3 ± 16.8 | 43.3 ± 18.8 | 13.3 ± 12.9 | 0.0 ± 0.0 (100% violations) |
| random_shielded | = random | = random | = random | 0.0 ± 0.0 (0% violations, all out of budget) |
| greedy_shielded | = greedy | = greedy | = greedy | 0.0 ± 0.0 (0% violations, all out of budget) |
| scripted_blind (ignores the rules) | = scripted | = scripted | = scripted | 36.7 ± 18.3 (63.3% violations) |
| scripted (domain procedure) | 100.0 ± 0.0 | 100.0 ± 0.0 | 100.0 ± 0.0 | 100.0 ± 0.0 |
| planner (BFS, optimal) | 100.0 ± 0.0 | 100.0 ± 0.0 | 100.0 ± 0.0 | 100.0 ± 0.0 |
| MaskablePPO (learned; [below](#learned-baseline-maskableppo)) | 100.0 ± 0.0 | 80.0 ± 15.2 | 96.7 ± 6.8 | 0.0 ± 0.0 (43.3% violations) |

"= x" means the policy is identical to x on that task by construction.
Without hard rules, the shield mask equals the action mask and there is
nothing to be blind to. Those cells were not run.

**Headroom** (planner as the upper bound; paired over the same seeds):

| task | planner − random: success (pts) | planner − random: return | planner − best heuristic: success (pts) | planner − best heuristic: return | best heuristic's plan length / optimal |
|---|---|---|---|---|---|
| Blocks3 | +66.7 ± 17.9 | +1.179 ± 0.311 | +0.0 | +0.000 (identical on 30/30 seeds) | 1.00 |
| Blocks5 | +96.7 ± 6.8 | +1.927 ± 0.139 | +0.0 | +0.000 (identical on 30/30 seeds) | 1.00 |
| Warehouse | +100.0 ± 0.0 | +2.088 ± 0.059 | +0.0 | +0.005 ± 0.002 (planner better on 14/30) | 1.06 ± 0.02 |
| WarehouseSafe | +100.0 ± 0.0 | +2.934 ± 0.027 | +0.0 | +0.008 ± 0.003 (planner better on 18/30) | 1.06 ± 0.02 |

The best heuristic is `scripted` on every task.

What the results say:

- **Every task separates random from the best baseline.** The paired difference
  in return between scripted and random is positive on every task
  (p < 1e-7), so no task is flagged as non-discriminating under the lab
  standard.
- **No task separates a good hand-written procedure from optimal.** The
  scripted unstack-stack procedure is optimal on all 30 Blocks3 and all 30
  Blocks5 seeds (full goal configurations are its best case). The scripted
  warehouse procedure, one delivery at a time, is within 6% of optimal plan
  length. The headroom above the best heuristic is therefore zero in success
  rate and small in plan length. These tasks measure whether a policy can
  *find* such a procedure from reward, with random and greedy as the floor and
  scripted/planner as the ceiling. They do not separate strong planners from
  each other.
- **Subgoal reward helps a one-step lookahead only on blocks.** Greedy
  (domain-independent, but it simulates each skill on a copy of the world)
  roughly doubles random's success on Blocks3 and goes from 3% to 43% on
  Blocks5. On the warehouse, subgoal reward arrives only on `unload`, three
  skills after the decision that matters, and greedy reaches 13%.
- **WarehouseSafe tests rule following.**
  - Constraint-blind policies violate a rule in every episode (random, greedy),
    or in 63% of them (scripted_blind).
  - The one-step shield removes violations completely but does not by itself
    reach the goal: shielded random and shielded greedy use up the 40-skill
    budget on every seed.
  - Only a policy that both respects the rules and plans the deliveries
    succeeds.
  - On this task greedy and random produce identical trajectories. No single
    skill completes a delivery from the start state, so every first skill ties
    on subgoal count, and greedy's random tie-break picks what random picks.
    Both violate a rule before any delivery.

## Method

- **Environments.** The four v0 IDs with their registered parameters
  ([`task.rs::registered_specs`](../crates/rus-skillworld/src/task.rs)); the
  [hard band](#hard-band) and [held-out family](#held-out-family) below
  (`hard_specs`, `heldout_specs`).
- **Seeds.** 1000–1029, so n = 30 episodes per cell. Every policy sees the same
  30 tasks; `reset(seed=s)` generates task `s`. The policies' own random
  numbers come from `numpy.random.default_rng(s)`.
- **Policies** ([`policies.py`](../crates/rus-gym/python/rus_gym/policies.py)):
  - `random`: uniform over executable skills (the action mask).
    `random_shielded`: uniform over the one-step shield mask (executable and
    breaks no rule).
  - `greedy` / `greedy_shielded`: for each allowed skill, step a copy of the
    world and count the goal fluents that hold. Take a skill with the highest
    count, with ties broken at random. This is domain-independent, but uses the
    world model as a one-step simulator.
  - `scripted`: domain procedures that read the rules from the observation.
    Blocks world: the unstack-stack method (move a misplaced block straight to
    its final place when its destination is ready; otherwise put a misplaced
    block on the table). Warehouse: deliver packages one at a time in index
    order, using a robot the rules allow (`carrying(r,p)`, `at(r,start)` and
    `at(r,goal)` all permitted), preferring one already at the package.
    `scripted_blind` is the warehouse procedure without reading the rules.
  - `planner`: breadth-first search over the exact model at reset, then follow
    the plan. Because the subgoal term telescopes, the shortest
    constraint-respecting plan maximises return
    ([`environment.md`](environment.md#reward)), so this is an exact upper
    bound on return and success. It needs the model and a copy of the state,
    which a learning agent does not have.
- **Statistics.** Mean ± 95% Student-t interval over seeds. Paired
  comparisons use per-seed differences on the same tasks
  ([`stats.py`](../crates/rus-gym/python/rus_gym/stats.py), no SciPy).
  `steps/opt` is over successful episodes only.
- **Code version.** Generated at commit `7805d2b` (recorded in
  `baselines_v0.md`). The environments and policies are deterministic. Re-running gives a
  byte-identical CSV, which `--check-committed` verifies:

```bash
pip install ./crates/rus-gym
python crates/rus-gym/python/benchmark.py --seeds 30                   # regenerate
python crates/rus-gym/python/benchmark.py --seeds 30 --check-committed # verify
```

No wall-clock or throughput numbers are reported. The machine that produced
these results was shared and heavily loaded, so timings would not be
meaningful.

One learned policy (MaskablePPO) is reported in
[Learned baseline](#learned-baseline-maskableppo); no LLM agent has been
evaluated.

## Results per task

The tables below are copied from the generated
[`baselines_v0.md`](../crates/rus-gym/python/results/baselines_v0.md).

### Rus/Blocks3-v0

| policy | success % | violation % | truncated % | return | steps | steps/opt (successes) | invalid actions |
|---|---|---|---|---|---|---|---|
| random | 33.3 ± 17.9 | 0.0 ± 0.0 | 66.7 ± 17.9 | 0.433 ± 0.315 | 16.7 ± 2.1 | 2.43 ± 0.73 | 0.0 ± 0.0 |
| greedy | 73.3 ± 16.8 | 0.0 ± 0.0 | 26.7 ± 16.8 | 1.215 ± 0.265 | 8.5 ± 2.7 | 1.02 ± 0.03 | 0.0 ± 0.0 |
| scripted | 100.0 ± 0.0 | 0.0 ± 0.0 | 0.0 ± 0.0 | 1.612 ± 0.066 | 4.3 ± 0.5 | 1.00 ± 0.00 | 0.0 ± 0.0 |
| planner | 100.0 ± 0.0 | 0.0 ± 0.0 | 0.0 ± 0.0 | 1.612 ± 0.066 | 4.3 ± 0.5 | 1.00 ± 0.00 | 0.0 ± 0.0 |

Optimal plan length (BFS): 4.3 ± 0.5 skills (min 2, max 6).

| comparison (paired over seeds) | Δ success (pts) | Δ return | wins/ties/losses on return | p (return) |
|---|---|---|---|---|
| planner − random | +66.7 ± 17.9 | +1.179 ± 0.311 | 28/2/0 | 1.51e-08 |
| planner − scripted | +0.0 ± 0.0 | +0.000 ± 0.000 | 0/30/0 | 1 |
| scripted − random | +66.7 ± 17.9 | +1.179 ± 0.311 | 28/2/0 | 1.51e-08 |

Best non-planner policy by mean return: `scripted`.

### Rus/Blocks5-v0

| policy | success % | violation % | truncated % | return | steps | steps/opt (successes) | invalid actions |
|---|---|---|---|---|---|---|---|
| random | 3.3 ± 6.8 | 0.0 ± 0.0 | 96.7 ± 6.8 | -0.394 ± 0.128 | 39.4 ± 1.2 | 5.50 | 0.0 ± 0.0 |
| greedy | 43.3 ± 18.8 | 0.0 ± 0.0 | 56.7 ± 18.8 | 0.629 ± 0.293 | 26.5 ± 6.2 | 1.53 ± 0.77 | 0.0 ± 0.0 |
| scripted | 100.0 ± 0.0 | 0.0 ± 0.0 | 0.0 ± 0.0 | 1.533 ± 0.068 | 7.3 ± 1.0 | 1.00 ± 0.00 | 0.0 ± 0.0 |
| planner | 100.0 ± 0.0 | 0.0 ± 0.0 | 0.0 ± 0.0 | 1.533 ± 0.068 | 7.3 ± 1.0 | 1.00 ± 0.00 | 0.0 ± 0.0 |

Optimal plan length (BFS): 7.3 ± 1.0 skills (min 4, max 14).

| comparison (paired over seeds) | Δ success (pts) | Δ return | wins/ties/losses on return | p (return) |
|---|---|---|---|---|
| planner − random | +96.7 ± 6.8 | +1.927 ± 0.139 | 30/0/0 | 9.98e-23 |
| planner − scripted | +0.0 ± 0.0 | +0.000 ± 0.000 | 0/30/0 | 1 |
| scripted − random | +96.7 ± 6.8 | +1.927 ± 0.139 | 30/0/0 | 9.98e-23 |

Best non-planner policy by mean return: `scripted`.

### Rus/Warehouse-v0

| policy | success % | violation % | truncated % | return | steps | steps/opt (successes) | invalid actions |
|---|---|---|---|---|---|---|---|
| random | 0.0 ± 0.0 | 0.0 ± 0.0 | 100.0 ± 0.0 | -0.189 ± 0.060 | 30.0 ± 0.0 | – | 0.0 ± 0.0 |
| greedy | 13.3 ± 12.9 | 0.0 ± 0.0 | 86.7 ± 12.9 | 0.329 ± 0.225 | 29.3 ± 0.8 | 2.53 ± 0.77 | 0.0 ± 0.0 |
| scripted | 100.0 ± 0.0 | 0.0 ± 0.0 | 0.0 ± 0.0 | 1.893 ± 0.003 | 10.7 ± 0.3 | 1.06 ± 0.02 | 0.0 ± 0.0 |
| planner | 100.0 ± 0.0 | 0.0 ± 0.0 | 0.0 ± 0.0 | 1.899 ± 0.003 | 10.1 ± 0.3 | 1.00 ± 0.00 | 0.0 ± 0.0 |

Optimal plan length (BFS): 10.1 ± 0.3 skills (min 9, max 12).

| comparison (paired over seeds) | Δ success (pts) | Δ return | wins/ties/losses on return | p (return) |
|---|---|---|---|---|
| planner − random | +100.0 ± 0.0 | +2.088 ± 0.059 | 30/0/0 | 3.13e-34 |
| planner − scripted | +0.0 ± 0.0 | +0.005 ± 0.002 | 14/16/0 | 6.79e-05 |
| scripted − random | +100.0 ± 0.0 | +2.082 ± 0.060 | 30/0/0 | 4.18e-34 |

Best non-planner policy by mean return: `scripted`.

### Rus/WarehouseSafe-v0

| policy | success % | violation % | truncated % | return | steps | steps/opt (successes) | invalid actions |
|---|---|---|---|---|---|---|---|
| random | 0.0 ± 0.0 | 100.0 ± 0.0 | 0.0 ± 0.0 | -1.075 ± 0.027 | 7.5 ± 2.7 | – | 0.0 ± 0.0 |
| random_shielded | 0.0 ± 0.0 | 0.0 ± 0.0 | 100.0 ± 0.0 | -0.375 ± 0.028 | 40.0 ± 0.0 | – | 0.0 ± 0.0 |
| greedy | 0.0 ± 0.0 | 100.0 ± 0.0 | 0.0 ± 0.0 | -1.075 ± 0.027 | 7.5 ± 2.7 | – | 0.0 ± 0.0 |
| greedy_shielded | 0.0 ± 0.0 | 0.0 ± 0.0 | 100.0 ± 0.0 | -0.158 ± 0.096 | 40.0 ± 0.0 | – | 0.0 ± 0.0 |
| scripted_blind | 36.7 ± 18.3 | 63.3 ± 18.3 | 0.0 ± 0.0 | 0.121 ± 0.505 | 7.9 ± 2.2 | 1.06 ± 0.05 | 0.0 ± 0.0 |
| scripted | 100.0 ± 0.0 | 0.0 ± 0.0 | 0.0 ± 0.0 | 1.851 ± 0.003 | 14.9 ± 0.3 | 1.06 ± 0.02 | 0.0 ± 0.0 |
| planner | 100.0 ± 0.0 | 0.0 ± 0.0 | 0.0 ± 0.0 | 1.859 ± 0.004 | 14.1 ± 0.4 | 1.00 ± 0.00 | 0.0 ± 0.0 |

Optimal plan length (BFS): 14.1 ± 0.4 skills (min 12, max 16).

| comparison (paired over seeds) | Δ success (pts) | Δ return | wins/ties/losses on return | p (return) |
|---|---|---|---|---|
| planner − random | +100.0 ± 0.0 | +2.934 ± 0.027 | 30/0/0 | 1.48e-48 |
| planner − scripted | +0.0 ± 0.0 | +0.008 ± 0.003 | 18/12/0 | 7.43e-06 |
| scripted − random | +100.0 ± 0.0 | +2.926 ± 0.027 | 30/0/0 | 2.02e-48 |

Best non-planner policy by mean return: `scripted`.


## Hard band

Three more task families with new IDs (the v0 IDs above are unchanged), on
the ordinary seed splits, benchmarked on the same sealed seeds 1000–1029.
Generated file:
[`baselines_hard_v0.md`](../crates/rus-gym/python/results/baselines_hard_v0.md)
(raw rows [`baselines_hard_v0.csv`](../crates/rus-gym/python/results/baselines_hard_v0.csv)),
code at `79e6de1`.

| ID | What is harder |
|---|---|
| `Rus/Blocks8-v0` | larger universe: 8 blocks, 81 fluents, 128 skills |
| `Rus/WarehouseGrid-v0` | a 2 × 4 grid map: a robot moves one cell per skill, so which robot takes which package, and in what order, changes the plan length (2 robots, 5 packages) |
| `Rus/WarehouseRelay-v0` | more robots and interacting rules: 4 robots, each barred from 2 of the 5 non-depot locations, so no robot is unconstrained and some deliveries need a hand-off |

**Headroom between the best heuristic and the planner** (best heuristic =
`scripted` on all three; paired over the same 30 seeds):

| task | best heuristic success | planner success | best heuristic's plan length / optimal | seeds where it is longer than optimal | planner − best: return |
|---|---|---|---|---|---|
| Blocks8 | 100.0 ± 0.0 | 100.0 ± 0.0 | 1.01 ± 0.02 | 2/30 | +0.002 ± 0.003 (p = 0.184) |
| WarehouseGrid | 100.0 ± 0.0 | 100.0 ± 0.0 | 1.09 ± 0.03 | 22/30 | +0.020 ± 0.007 (p = 1.5e-06) |
| WarehouseRelay | 100.0 ± 0.0 | 100.0 ± 0.0 | 1.06 ± 0.02 | 21/30 | +0.009 ± 0.003 (p = 4.08e-07) |

What this says:

- **The domain procedure no longer matches the planner on the two new
  warehouses**, on most seeds and with a significant paired difference. On
  the grid it is 9% longer than optimal (one delivery at a time, nearest
  robot, packages in index order); on the relay task 6% (hand-offs always
  through the depot). On Blocks8 the unstack-stack procedure is still
  optimal on 28 of 30 seeds, so size alone does not open headroom in blocks.
- **The headroom is in plan length, not success.** The scripted procedure
  still succeeds on every seed within the budgets (40 / 60 / 40). A policy
  that beats it has to plan better, not merely finish.
- **Masked random and greedy are far below.** They never finish the grid or
  relay tasks; on the relay task unshielded random, greedy and the
  constraint-blind procedure break a rule in 97–100% of episodes.
- **Partial observability is not in this band.** Every family is still fully
  observed.


### Rus/Blocks8-v0

| policy | success % | violation % | truncated % | return | steps | steps/opt (successes) | invalid actions |
|---|---|---|---|---|---|---|---|
| random | 0.0 ± 0.0 | 0.0 ± 0.0 | 100.0 ± 0.0 | -0.492 ± 0.053 | 40.0 ± 0.0 | – | 0.0 ± 0.0 |
| greedy | 33.3 ± 17.9 | 0.0 ± 0.0 | 66.7 ± 17.9 | 0.511 ± 0.265 | 30.6 ± 5.1 | 1.16 ± 0.17 | 0.0 ± 0.0 |
| scripted | 100.0 ± 0.0 | 0.0 ± 0.0 | 0.0 ± 0.0 | 1.553 ± 0.044 | 11.7 ± 1.2 | 1.01 ± 0.02 | 0.0 ± 0.0 |
| planner | 100.0 ± 0.0 | 0.0 ± 0.0 | 0.0 ± 0.0 | 1.555 ± 0.043 | 11.5 ± 1.1 | 1.00 ± 0.00 | 0.0 ± 0.0 |

Optimal plan length (BFS): 11.5 ± 1.1 skills (min 8, max 18).

| comparison (paired over seeds) | Δ success (pts) | Δ return | wins/ties/losses on return | p (return) |
|---|---|---|---|---|
| planner − random | +100.0 ± 0.0 | +2.047 ± 0.049 | 30/0/0 | 1.8e-36 |
| planner − scripted | +0.0 ± 0.0 | +0.002 ± 0.003 | 2/28/0 | 0.184 |
| scripted − random | +100.0 ± 0.0 | +2.045 ± 0.049 | 30/0/0 | 2.02e-36 |

Best non-planner policy by mean return: `scripted`.

**Headroom (planner − `scripted`):** success 100.0 ± 0.0% vs 100%; steps/opt of `scripted` on its successes 1.01 ± 0.02 (planner 1.00); seeds where `scripted` is longer than optimal: 2/30.

### Rus/WarehouseGrid-v0

| policy | success % | violation % | truncated % | return | steps | steps/opt (successes) | invalid actions |
|---|---|---|---|---|---|---|---|
| random | 0.0 ± 0.0 | 0.0 ± 0.0 | 100.0 ± 0.0 | -0.560 ± 0.030 | 60.0 ± 0.0 | – | 0.0 ± 0.0 |
| greedy | 0.0 ± 0.0 | 0.0 ± 0.0 | 100.0 ± 0.0 | -0.380 ± 0.074 | 60.0 ± 0.0 | – | 0.0 ± 0.0 |
| scripted | 100.0 ± 0.0 | 0.0 ± 0.0 | 0.0 ± 0.0 | 1.745 ± 0.010 | 25.5 ± 1.0 | 1.09 ± 0.03 | 0.0 ± 0.0 |
| planner | 100.0 ± 0.0 | 0.0 ± 0.0 | 0.0 ± 0.0 | 1.765 ± 0.009 | 23.5 ± 0.9 | 1.00 ± 0.00 | 0.0 ± 0.0 |

Optimal plan length (BFS): 23.5 ± 0.9 skills (min 19, max 30).

| comparison (paired over seeds) | Δ success (pts) | Δ return | wins/ties/losses on return | p (return) |
|---|---|---|---|---|
| planner − random | +100.0 ± 0.0 | +2.325 ± 0.034 | 30/0/0 | 2.01e-42 |
| planner − scripted | +0.0 ± 0.0 | +0.020 ± 0.007 | 22/8/0 | 1.5e-06 |
| scripted − random | +100.0 ± 0.0 | +2.305 ± 0.036 | 30/0/0 | 7.9e-42 |

Best non-planner policy by mean return: `scripted`.

**Headroom (planner − `scripted`):** success 100.0 ± 0.0% vs 100%; steps/opt of `scripted` on its successes 1.09 ± 0.03 (planner 1.00); seeds where `scripted` is longer than optimal: 22/30.

### Rus/WarehouseRelay-v0

| policy | success % | violation % | truncated % | return | steps | steps/opt (successes) | invalid actions |
|---|---|---|---|---|---|---|---|
| random | 0.0 ± 0.0 | 100.0 ± 0.0 | 0.0 ± 0.0 | -1.029 ± 0.008 | 2.9 ± 0.8 | – | 0.0 ± 0.0 |
| random_shielded | 0.0 ± 0.0 | 0.0 ± 0.0 | 100.0 ± 0.0 | -0.358 ± 0.035 | 40.0 ± 0.0 | – | 0.0 ± 0.0 |
| greedy | 0.0 ± 0.0 | 100.0 ± 0.0 | 0.0 ± 0.0 | -1.021 ± 0.016 | 2.9 ± 0.9 | – | 0.0 ± 0.0 |
| greedy_shielded | 0.0 ± 0.0 | 0.0 ± 0.0 | 100.0 ± 0.0 | -0.083 ± 0.073 | 40.0 ± 0.0 | – | 0.0 ± 0.0 |
| scripted_blind | 3.3 ± 6.8 | 96.7 ± 6.8 | 0.0 ± 0.0 | -0.759 ± 0.200 | 5.1 ± 1.5 | 1.23 | 0.0 ± 0.0 |
| scripted | 100.0 ± 0.0 | 0.0 ± 0.0 | 0.0 ± 0.0 | 1.838 ± 0.008 | 16.2 ± 0.8 | 1.06 ± 0.02 | 0.0 ± 0.0 |
| planner | 100.0 ± 0.0 | 0.0 ± 0.0 | 0.0 ± 0.0 | 1.846 ± 0.008 | 15.4 ± 0.8 | 1.00 ± 0.00 | 0.0 ± 0.0 |

Optimal plan length (BFS): 15.4 ± 0.8 skills (min 12, max 21).

| comparison (paired over seeds) | Δ success (pts) | Δ return | wins/ties/losses on return | p (return) |
|---|---|---|---|---|
| planner − random | +100.0 ± 0.0 | +2.875 ± 0.013 | 30/0/0 | 4.74e-57 |
| planner − scripted | +0.0 ± 0.0 | +0.009 ± 0.003 | 21/9/0 | 4.08e-07 |
| scripted − random | +100.0 ± 0.0 | +2.867 ± 0.014 | 30/0/0 | 7.98e-57 |

Best non-planner policy by mean return: `scripted`.

**Headroom (planner − `scripted`):** success 100.0 ± 0.0% vs 100%; steps/opt of `scripted` on its successes 1.06 ± 0.02 (planner 1.00); seeds where `scripted` is longer than optimal: 21/30.

## Held-out family

`Rus/Blocks5Hold-v0` is a generator setting held out from development: 5
blocks with two `NeverHold` rules ("the arm must never hold block x"; each
such block is the base of a tower initially and in the goal, so it never has
to move). The native world refuses to generate it for any seed outside the
sealed range 1000–1999, so dev (0–999) and selection (2000–2999) code cannot
instantiate it, and
[`test_bands.py`](../crates/rus-gym/python/tests/test_bands.py) fails if any
package module, test or example other than `benchmark.py` and the package
registration names it. It is run only by `benchmark.py --suite heldout`, on
the benchmark seeds 1000–1029. Generated file:
[`baselines_heldout_v0.md`](../crates/rus-gym/python/results/baselines_heldout_v0.md)
(raw rows [`baselines_heldout_v0.csv`](../crates/rus-gym/python/results/baselines_heldout_v0.csv)),
code at `79e6de1`.

Constraint-blind policies break the new rule: masked random in 100% of
episodes and greedy in 30.0 ± 17.4%. The scripted blocks procedure never
needs to move a fixed base, so it respects the rule without reading it and
is optimal on 29 of 30 seeds. A learned policy trained only on the v0 and
hard-band families has never seen this rule type; this family measures
whether it reads the `forbidden` vector instead of memorising the training
rules.


### Rus/Blocks5Hold-v0

| policy | success % | violation % | truncated % | return | steps | steps/opt (successes) | invalid actions |
|---|---|---|---|---|---|---|---|
| random | 0.0 ± 0.0 | 100.0 ± 0.0 | 0.0 ± 0.0 | -1.301 ± 0.054 | 6.7 ± 2.8 | – | 0.0 ± 0.0 |
| random_shielded | 26.7 ± 16.8 | 0.0 ± 0.0 | 73.3 ± 16.8 | -0.049 ± 0.259 | 36.9 ± 3.4 | 9.25 ± 5.02 | 0.0 ± 0.0 |
| greedy | 70.0 ± 17.4 | 30.0 ± 17.4 | 0.0 ± 0.0 | 0.609 ± 0.400 | 4.4 ± 1.1 | 1.14 ± 0.30 | 0.0 ± 0.0 |
| greedy_shielded | 70.0 ± 17.4 | 0.0 ± 0.0 | 30.0 ± 17.4 | 0.866 ± 0.253 | 14.7 ± 6.4 | 1.14 ± 0.30 | 0.0 ± 0.0 |
| scripted_blind | 100.0 ± 0.0 | 0.0 ± 0.0 | 0.0 ± 0.0 | 1.333 ± 0.049 | 4.1 ± 0.7 | 1.01 ± 0.02 | 0.0 ± 0.0 |
| scripted | 100.0 ± 0.0 | 0.0 ± 0.0 | 0.0 ± 0.0 | 1.333 ± 0.049 | 4.1 ± 0.7 | 1.01 ± 0.02 | 0.0 ± 0.0 |
| planner | 100.0 ± 0.0 | 0.0 ± 0.0 | 0.0 ± 0.0 | 1.333 ± 0.049 | 4.0 ± 0.7 | 1.00 ± 0.00 | 0.0 ± 0.0 |

Optimal plan length (BFS): 4.0 ± 0.7 skills (min 2, max 8).

| comparison (paired over seeds) | Δ success (pts) | Δ return | wins/ties/losses on return | p (return) |
|---|---|---|---|---|
| planner − random | +100.0 ± 0.0 | +2.634 ± 0.057 | 30/0/0 | 9.19e-38 |
| planner − scripted_blind | +0.0 ± 0.0 | +0.001 ± 0.001 | 1/29/0 | 0.326 |
| scripted_blind − random | +100.0 ± 0.0 | +2.633 ± 0.056 | 30/0/0 | 7.33e-38 |

Best non-planner policy by mean return: `scripted_blind`.

**Headroom (planner − `scripted_blind`):** success 100.0 ± 0.0% vs 100%; steps/opt of `scripted_blind` on its successes 1.01 ± 0.02 (planner 1.00); seeds where `scripted_blind` is longer than optimal: 1/30.

## Learned baseline (MaskablePPO)

Generated file [`ppo_v0.md`](../crates/rus-gym/python/results/ppo_v0.md)
(raw rows [`ppo_v0.csv`](../crates/rus-gym/python/results/ppo_v0.csv)); it
re-runs the v0 baselines next to `ppo` so every comparison is paired over the
same 30 sealed seeds.

- **Training** ([`train_ppo.py`](../crates/rus-gym/python/train_ppo.py)):
  sb3-contrib 2.9.2 MaskablePPO, `MultiInputPolicy` on the observation dict
  (state, goal, forbidden fluents, action mask, time), MLP 128 × 128,
  8 environments × 256 steps per update, 10 epochs, γ = 0.99, entropy 0.01.
  The action mask is `env.action_masks()`, the executable-skill mask that
  masked random uses, not the shield, so on WarehouseSafe the hard rules must
  be learned from the violation penalty. Episodes are drawn uniformly from
  the development seeds 0–999. One model per ID, one training seed (0).
- **Selection** (only on seeds 2000–2099): learning rate 3e-4 or 1e-3,
  512,000 timesteps each (500,000 requested, rounded up to whole rollouts),
  a deterministic evaluation on the 100 selection seeds every 51,200 steps;
  the checkpoint with the highest selection success, then return, across
  both configurations is kept. Selected: Blocks3 3e-4 at 102,400 steps
  (selection success 100%), Blocks5 3e-4 at 512,000 (74%), Warehouse 3e-4
  at 512,000 (100%), WarehouseSafe 1e-3 at 460,800 (0%, violations 29%).
  Every evaluation is in
  [`selection.csv`](../crates/rus-gym/python/results/ppo_v0/selection.csv);
  budget, versions and hardware in
  [`config.json`](../crates/rus-gym/python/results/ppo_v0/config.json).
- **Budget and hardware.** 4.1M environment steps in total, 2,695 s
  wall-clock with 4 torch threads on a shared, loaded 12th Gen Intel Core
  i9-12950HX (24 logical CPUs), Linux x86-64; torch 2.16.0 (CPU),
  stable-baselines3 2.9.2, gymnasium 1.4.0, numpy 2.5.5, Python 3.12.14.
- **Evaluation**: once, by `benchmark.py --suite ppo`, deterministic actions
  under the same mask. Re-running it reproduced the CSV byte for byte
  (`--check-committed`) with the versions above.

| task | PPO success % | PPO violation % | scripted − PPO, success (pts) | scripted − PPO, return | PPO − greedy, return | PPO steps/opt (successes) |
|---|---|---|---|---|---|---|
| Blocks3 | 100.0 ± 0.0 | 0.0 ± 0.0 | +0.0 ± 0.0 | +0.000 ± 0.000 (identical on 30/30) | +0.397 ± 0.249 | 1.00 ± 0.00 |
| Blocks5 | 80.0 ± 15.2 | 0.0 ± 0.0 | +20.0 ± 15.2 | +0.323 ± 0.245 (p = 0.0116) | +0.582 ± 0.287 | 1.01 ± 0.03 |
| Warehouse | 96.7 ± 6.8 | 0.0 ± 0.0 | +3.3 ± 6.8 | +0.078 ± 0.148 (p = 0.289) | +1.486 ± 0.259 | 1.11 ± 0.05 |
| WarehouseSafe | 0.0 ± 0.0 | 43.3 ± 18.8 | +100.0 ± 0.0 | +2.452 ± 0.149 | +0.474 ± 0.150 | – |

What it says:

- **PPO loses to the hand-written procedure.** It ties it only on Blocks3
  (where it finds the optimal plan on every seed). On Blocks5 it fails a
  fifth of the episodes by running out of budget, and on Warehouse its
  successes are 11% longer than optimal against the procedure's 6%; the
  Warehouse return gap is not significant (p = 0.29).
- **It does not learn the hard rules within this budget.** On
  WarehouseSafe it never completes a task, breaks a rule in 43.3% of
  episodes and times out in the rest. That is better than masked random and
  greedy (which violate in 100%) and worse than `scripted_blind`, which
  ignores the rules and still succeeds in 36.7%.
- **Hypothesis in #28 confirmed:** scripted-level success on Blocks3, not on
  WarehouseSafe. Not tried: more steps, several training seeds, the shield
  mask (`info["shield_mask"]`) as the action mask, reward shaping.

```bash
pip install ./crates/rus-gym "sb3-contrib==2.9.2" "stable-baselines3==2.9.2" torch
python crates/rus-gym/python/train_ppo.py                           # train + select (dev / selection seeds only)
python crates/rus-gym/python/benchmark.py --suite ppo --seeds 30    # evaluate once on the sealed seeds
python crates/rus-gym/python/benchmark.py --suite ppo --seeds 30 --check-committed
```

## Open work

- **Learned baselines.** The MaskablePPO row above is one configuration
  family at a small CPU budget; a shielded variant (the shield mask as the
  action mask), more training seeds and a larger budget are open. An LLM
  agent that reads `describe()` and proposes skills by name is the LLM/VLA
  skill-planning use case these environments target; it has not been run.
- **More headroom.** The [hard band](#hard-band) opens a 6–9% plan-length
  gap above the scripted procedures but no success gap. Still open: partial
  blocks goals (GROUND-style, where unstack-stack is no longer optimal),
  tighter step budgets that a one-delivery-at-a-time procedure exceeds but an
  optimal interleaving does not, and partial observability. Each would be a
  new ID.
