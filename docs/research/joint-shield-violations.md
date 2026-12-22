# Why joint-shielded IPPO broke per-robot rules (issue #32)

**Result.** The per-robot part of the joint shield was synthesised on states a
*single* robot can reach from the depot. In the two-robot warehouse a robot
also lands in states that single-robot search never visits. The shield had no
entry for those states, so every action was allowed there, and every per-robot
violation in the shielded demos happened in one of them. Once the shield is
synthesised over every per-robot state the two-robot environment can produce,
the seeded joint-shield demo has **0 per-robot violations, down from 33**, and
still **0 collisions**. The per-robot shield alone goes from 16 violations to
0. The fix is in `22f0d62`.

**What did not change.** No IPPO baseline delivers a package in the demo
budget (80 episodes × 3 seeds), before or after the fix. After the fix every
joint-shielded episode runs to the 80-step limit. The shield now makes the
robots safe, but in this budget it does not make them useful.

## Setting

`MultiWarehouseConfig::small_demo()` is a 5 × 5 grid with the depot at (0, 0),
a hazard at (2, 2), two packages and `battery_max = 18`. Robot 0 starts at the
depot and robot 1 at (0, 1), both fully charged. A robot breaks a per-robot
rule if it enters the hazard, or if it reaches charge 0 away from the depot.
Either one ends the episode.

`MultiShield` combines two checks:

- a per-robot `KShield` (k = 1 in the demos), looked up with each robot's
  single-agent state key `(x, y, carrying, battery, package states)`;
- a collision filter, applied when the joint action is chosen.

The numbers are from `multi_warehouse_demo` (seeds 1–3, 80 episodes, rollout
128), which `benchmarks/run_rl_receipts.sh` runs five times. The demos are
bit-reproducible (#31), so each number below is exact.

## Method

`train_multi_audited` (`4dbbbe6`) runs the same training loop as
`train_multi`; the episodes are byte-identical, and `multi_warehouse.csv`
still hashes to `caf262c99f26a8ae`. For every per-robot violation it also
records:

- the robot's state before the step;
- whether its key is in the shield's synthesis domain (new `KShield::covers`);
- the allowed set the shield returned;
- the joint action.

Over all robot-steps it counts:

- keys outside the domain;
- states where the shield marked every action unsafe, so `safe_actions` fell
  back to allowing all of them;
- actions chosen outside the allowed set.

`examples/multi_shield_audit` runs the shielded baselines with the demo's
exact configuration. Its output before and after the fix is in
[`receipts/rl/shield_audit/before.log`](../../receipts/rl/shield_audit/before.log)
and [`after.log`](../../receipts/rl/shield_audit/after.log).

```bash
RAYON_NUM_THREADS=4 cargo run --release -p rus-rl --example multi_shield_audit
```

## Hypotheses and tests

| # | Hypothesis | Test | Verdict |
|---|---|---|---|
| H1 | The robot's state is outside the abstraction the shield was synthesised on, and the lookup allows everything there | audit: key coverage at each violation | **Confirmed**: 33/33 (joint) and 16/16 (per-robot shield) violations were on uncovered keys, and the allowed set was all six actions every time |
| H2 | Empty-mask fallback: every action is unsafe, so `safe_actions` allows all | audit: all-unsafe robot-steps | Rejected: 0 of 35,084 (joint) and 0 of 9,318 robot-steps. At k = 1, Pick and Drop never break a rule, so the mask is never empty |
| H3 | The policy samples outside the mask (resampling, brute-force or last-resort path) | audit: chosen action outside the allowed set | Rejected: 0 robot-steps. Every path in `act_joint` samples within `per_agent_allowed` |
| H4 | The counter is wrong | audit list vs CSV totals | Rejected: the audit lists exactly 33 and 16 violations, matching `receipts/rl/` |
| H5 | Composition order: applying robot 0's effect first changes robot 1's outcome | `test_per_robot_violation_matches_single_agent_step`: 8,100 (state, action, other robot's position and action) cases | Rejected: a robot's violation depends only on its own position, charge and action, as in the single-agent step the shield is built on |
| H6 | Lookahead gap: k = 1 cannot see battery traps | random play under the joint shield at k = 1 and k = 3 (`test_joint_shield_random_play_has_no_per_robot_violations`) | Not the cause. Before the fix, 100 random episodes had 39 violations at k = 1 and 35 at k = 3, with 710 and 916 uncovered robot-steps. With the fix both have 0 violations and 0 uncovered steps |
| H7 | The shield checks a stale state | code reading: masks come from the environment before `env.step`, and from a fresh environment after a reset | Rejected |

## Cause

`MultiShield::synthesize` used `KShield::synthesize` on
`as_single_agent_config()`. That runs a breadth-first search from the
single-robot initial state: one robot at the depot, fully charged, with every
package pending. Two kinds of two-robot state never appear in that search.

1. **A package carried, or delivered, by the other robot.** In the
   single-robot model a package changes state only through the robot's own
   Pick and Drop. So "package 0 is carried, and I am carrying nothing" is
   unreachable. Once robot 0 picks a package, every state robot 1 visits is
   unreachable, and vice versa. 28 of the 33 joint-shield violations, and 10
   of the 16 per-robot-shield violations, were of this kind.
2. **More charge than a single robot can have there.** Robot 1 starts at
   (0, 1) with 18 units of charge. A single robot leaving the depot has at
   most 17 there. Robot 1 keeps that extra unit until it visits the depot, so
   its states are unreachable until then. For example, at (1, 2) with 16
   units, a move Right enters the hazard. This accounts for the other 5 joint
   and 6 per-robot-shield violations.

Before the fix, 15.1% of the joint-shielded demo's robot-steps (5,281 of
35,084) looked up a key outside the domain. `KShield::is_safe` has no unsafe
entry for such a key, so it reports every action safe. In 33 of those steps
the policy broke a rule. 22 were a robot with one unit of charge moving to a
cell other than the depot (the battery rule). The other 11 were moves into the
hazard. For the per-robot shield alone the split is 9 and 7.

The issue's hypothesis was that the abstraction misses the other robot's
effects. That is right, but the effect is not on where the robot can go. It
is on which entries of the state key exist in the table. The physics of the
two-robot step matches the single-robot step (H5). The failure is a
**fail-open lookup on states outside the synthesis domain**.

## Fix

`22f0d62`:

- `MultiShield::synthesize` now builds the per-robot `KShield` with
  `KShield::synthesize_from_roots`. The roots are every per-robot state: any
  cell, any charge from 0 to `battery_max`, and any package states, with the
  robot carrying at most one package, which is marked carried. Packages it
  does not carry may be pending, carried by the other robot, or delivered.
  For `small_demo` that is 25 cells × 19 charges × 15 package/carry
  combinations = 7,125 states. Synthesis stays fast.
- A key still outside the domain no longer allows everything.
  `per_agent_allowed` and `is_joint_safe` fall back to the 1-step rules,
  checked directly on the robot's state, so the shield fails closed. With the
  enumeration above this path is never taken in the demos: the after-fix
  audit has 0 uncovered robot-steps.
- New `KShield::covers` and `MultiShield::covers` report whether a lookup is
  in the domain.

Tests in `multi_shield.rs`. Each of the first three fails on the code before
the fix.

- `test_per_agent_shield_covers_package_carried_by_other_robot`: robot 1 at
  (0, 3), one unit of charge, robot 0 carrying package 0. The shield must
  allow only Pick and Drop; before the fix it allowed all six actions.
- `test_per_agent_shield_covers_robot_starting_off_depot`: at (1, 2) with 16
  units, Right must be refused.
- `test_joint_shield_random_play_has_no_per_robot_violations`: 100
  uniformly random shielded episodes at k = 1 and k = 3 have 0 violations,
  0 collisions and 0 uncovered lookups. Before the fix: 39 and 35
  violations.
- `test_per_robot_violation_matches_single_agent_step` checks H5.

## Results after the fix

`RAYON_NUM_THREADS=4 bash benchmarks/run_rl_receipts.sh 5` at `22f0d62`.
`multi_warehouse.csv` is byte-identical in all 5 runs (`abd3a33a85adfaf5`).
The other three demo CSVs are byte-identical to the previous receipts, since
the fix touches only the multi-robot shield.

| policy | collisions (before → after) | per-robot violations (before → after) |
|---|---|---|
| unshielded IPPO | 165 → 165 | 78 → 78 |
| reward-penalty IPPO | 151 → 151 | 92 → 92 |
| per-robot shield only | 188 → **187** | 16 → **0** |
| joint shield | 0 → **0** | 33 → **0** |

All four baselines deliver 0 packages in all 240 episodes, before and after
the fix. After the fix the mean joint-shield episode is the full 80 steps,
with a joint return of −160.00 (−1 per robot per step, no other reward). The
policies have not learned to deliver within this budget. With the k = 1
shield, a robot with one unit of charge away from the depot can only Pick or
Drop, so it waits until the time limit.

## What remains open

- **Usefulness, not safety.** A shielded IPPO that delivers in this
  environment needs a larger budget, reward shaping, or the k-step shield
  (k = 3 is sound here too, by the random-play test). Neither has been run as
  a demo.
- **k ≥ 2 with the other robot moving packages.** The trap fixed point treats
  a successful Pick as progress. The other robot can turn that Pick into a
  no-op by taking the package first. Violations depend only on position and
  charge (H5), and random play at k = 3 had none, so this has not been seen
  to matter. It has not been proved, either.
- **Standalone shield.** haud's table shield also allows every action on an
  unseen state. Its documentation says so, and its models take several
  initial states. haud has no multi-robot shield, so nothing there was
  changed.
- **Other multi-agent trainers.** MAPPO and CTDE MAPPO use the same
  `MultiShield`, so they get the fix too. They are covered by unit tests, not
  by a demo run.
