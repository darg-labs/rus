<p align="center"><img src="docs/assets/banner.svg" alt="A robotics runtime from Darg Labs where every step is checked. A plan graph is checked edge by edge; one edge, into a depot barred by a hard rule, is blocked." width="100%"></p>

**rus lets a robot take plans from a language model and actions from a learned policy, while an answer-set solver checks every step against hard rules written as logic.** It is a Rust workspace with Gymnasium environments, from [Darg Labs](https://github.com/darg-labs), an open-research lab for physical and industrial AI in Scotland, UK.

[![CI](https://github.com/darg-labs/rus/actions/workflows/ci.yml/badge.svg)](https://github.com/darg-labs/rus/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/darg-labs/rus)](https://github.com/darg-labs/rus/releases/latest)
[![docs](https://github.com/darg-labs/rus/actions/workflows/docs.yml/badge.svg)](https://darg-labs.github.io/rus/)
[![MSRV](https://img.shields.io/badge/MSRV-1.89%20(rus--rl%201.94)-orange.svg)](#minimum-supported-rust-version)
[![License](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue.svg)](#license)
[![Python 3.10–3.13](https://img.shields.io/badge/python-3.10%E2%80%933.13-3776ab.svg)](crates/rus-gym/pyproject.toml)
[![Release](https://img.shields.io/github/v/release/darg-labs/rus?include_prereleases&sort=semver)](https://github.com/darg-labs/rus/releases)
[![Open In Colab](https://colab.research.google.com/assets/colab-badge.svg)](https://colab.research.google.com/github/darg-labs/rus/blob/main/examples/notebooks/quickstart.ipynb)
[![OpenSSF Scorecard](https://api.securityscorecards.dev/projects/github.com/darg-labs/rus/badge)](https://scorecard.dev/viewer/?uri=github.com/darg-labs/rus)

[Quickstart](#quickstart) ·
[Results](#rl-environments) ·
[What doesn't work yet](#what-doesnt-work-yet) ·
[Roadmap](ROADMAP.md) ·
[Contributing](#contributing) ·
[Discussions](https://github.com/orgs/darg-labs/discussions)

**Integrations:** Gymnasium · [RLlib and CleanRL-style PPO examples](docs/rl-libraries.md) · TRL `environment_factory` for LLM planners (experimental) · [ROS 2 / Nav2 layer](docs/ros2-integration.md) (stub-tested in CI). **Contribute:** [robot safety engineer](https://github.com/orgs/darg-labs/discussions/11) or [robotics integration engineer](https://github.com/orgs/darg-labs/discussions/15) track · [good first issues](https://github.com/darg-labs/rus/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22) · [all tracks](https://github.com/orgs/darg-labs/discussions/9)

**At a glance**

- **What it is:** one answer-set (ASP) world model, solved with Clingo, that checks plans from a language model, shields learned policies and scores the `Rus/*-v0` Gymnasium tasks; around it, an experimental robot runtime with a ROS 2 compatibility layer.
- **Who it is for:** researchers in neurosymbolic planning, safe reinforcement learning and robot runtimes who want checks that are exact rather than judged by another model.
- **What is measured:** task success and hard-rule violations over 30 sealed benchmark seeds (mean ± 95% CI), and rule violations of learners with and without the shield. Every number has a row in [`CLAIMS.md`](CLAIMS.md).
- **Honest limits:** the one learned policy evaluated on `Rus/*-v0` (MaskablePPO, CPU budget) matches the hand-written procedure only on Blocks3 and never succeeds on WarehouseSafe, the world has no physics, and the ROS 2 / Nav2 demo is not in CI. See [What doesn't work yet](#what-doesnt-work-yet).

> **Headline result.** On `Rus/WarehouseSafe-v0`, masked random breaks a hard
> rule in 100% of episodes and a constraint-blind scripted policy succeeds in
> only 36.7 ± 18.3% of them (violating a rule in 63.3%), while the rule-reading
> domain procedure and the exact planner succeed in 100% (30 sealed benchmark
> seeds, 1000–1029, mean ± 95% CI). Receipt:
> [`baselines_v0.md`](crates/rus-gym/python/results/baselines_v0.md), raw rows
> in [`baselines_v0.csv`](crates/rus-gym/python/results/baselines_v0.csv).
> Every number in this README has a row in [`CLAIMS.md`](CLAIMS.md); the local
> CI logs are in [`receipts/ci/`](receipts/ci).

> **Shield result.** In a 6×6 grid warehouse, a DQN learner without a shield
> broke a hard rule 432 times in 200 training episodes on each of 3 seeds
> (the demos are bit-reproducible: 5 reruns gave identical CSVs; before the
> network weights were seeded, 5 reruns ranged 484–575); with the 1-step or
> k-step answer-set shield it broke none. Receipt: [`receipts/rl/summary.md`](receipts/rl/summary.md). The
> guarantee holds relative to the rules and the world model, which has no
> physics; see [What doesn't work yet](#what-doesnt-work-yet).

## Quickstart

[![Open In Colab](https://colab.research.google.com/assets/colab-badge.svg)](https://colab.research.google.com/github/darg-labs/rus/blob/main/examples/notebooks/quickstart.ipynb) No local setup: the [Colab quickstart notebook](examples/notebooks/quickstart.ipynb) installs `rus-gym` from GitHub (it builds the Rust extension, a few minutes on a free CPU runtime) and runs seeded `Rus/WarehouseSafe-v0` episodes with the shipped baselines, printing returns and shield blocks.

```bash
git clone https://github.com/darg-labs/rus.git && cd rus
cargo build --workspace && cargo test --workspace --lib
cargo run --release -p rus-rl --example shield_demo
```

The last command runs the **shielded RL** demo (Paper 2 — tabular Q-learning on a 6×6 hazard
grid: 98 training-time violations unshielded, **zero** under the shield;
[receipt](receipts/shield/shield_demo-2026-12-17.log)). The Gymnasium
environments have their own two-line quickstart under
[RL environments](#rl-environments).

<details>
<summary>Two more demos: GROUND against an LLM, and NL→Shield</summary>

Run the **GROUND** neurosymbolic planner against an LLM (Paper 1 — drop your
Ollama Cloud key in `.env`, then):

```bash
cargo run -p rus-neuroplan --example ground_demo
```

No key? [`docs/local-llm.md`](docs/local-llm.md) runs the same demo against a
local llama.cpp `llama-server` (or a local Ollama) with a pinned
Qwen2.5-3B-Instruct GGUF; [receipt](receipts/llm/ground_demo-local-qwen2.5-3b-2026-12-21.log).

Run **NL→Shield** end-to-end (Paper 2 §3.5 — natural-language safety rule →
ASP constraint → live shield synthesis):

```bash
cargo run --release -p rus-rl --example nl_to_shield_demo
```

</details>

## What rus is

One formal world model, written in Answer Set Programming (ASP) and solved
with Clingo, does three jobs:

- **It checks plans.** `rus-neuroplan` (GROUND) has a language model write the
  task as ASP, checks it against the domain, and repairs it using the
  solver's unsatisfiable cores (the repair method is published:
  [arXiv:2608.14771](https://arxiv.org/abs/2608.14771)).
- **It shields learners.** `rus-rl` synthesises a k-step shield from the same
  rules and removes unsafe actions before the policy picks one (lookup 27–43 ns,
  synthesis 68–72 ms at `n=12, k=7`, on a loaded machine). The shield is also
  published on its own as [haud](https://github.com/darg-labs/haud), for any
  Gymnasium env or planner.
- **It scores environments.** `rus-skillworld` compiles the domains into an
  exact step function, and `rus-gym` exposes them as `Rus/*-v0` Gymnasium
  tasks whose rewards come only from those checks.

Around this sits an **experimental runtime**: an internal message bus,
priority executors, a ROS 2 compatibility layer (tested against a stub
backend in CI; the Nav2 + Gazebo demo has run on one development machine)
and security hooks. For fleet-scale warehouse simulation, see the sibling
project [waremax](https://github.com/darg-labs/waremax).

## RL environments

**Skills in, verified subgoals out.** rus ships Gymnasium environments in
which a policy, either an RL agent or an LLM/VLA planner, chooses symbolic
skills (pick, place, navigate). The world checks every subgoal and every hard
rule exactly, and the reward comes from those checks alone. The world model is
the GROUND answer-set domain, compiled to an exact step function and checked
against Clingo.

Success rate (%) over the 30 benchmark seeds (mean ± 95% CI), from
[`docs/baselines.md`](docs/baselines.md); generated file
[`baselines_v0.md`](crates/rus-gym/python/results/baselines_v0.md), raw rows
[`baselines_v0.csv`](crates/rus-gym/python/results/baselines_v0.csv):

| policy | Blocks3 | Blocks5 | Warehouse | WarehouseSafe |
|---|---|---|---|---|
| random (masked) | 33.3 ± 17.9 | 3.3 ± 6.8 | 0.0 | 0.0 (violates a rule in 100%) |
| greedy (1-step subgoal lookahead) | 73.3 ± 16.8 | 43.3 ± 18.8 | 13.3 ± 12.9 | 0.0 (violates in 100%) |
| scripted, constraint-blind | – | – | – | 36.7 ± 18.3 (violates in 63.3%) |
| scripted (domain procedure) | 100 | 100 | 100 | 100 |
| planner (BFS, optimal upper bound) | 100 | 100 | 100 | 100 |
| MaskablePPO (learned, 512k steps per config) | 100.0 ± 0.0 | 80.0 ± 15.2 | 96.7 ± 6.8 | 0.0 ± 0.0 (violates in 43.3%) |

Every task separates random from the best baseline. A hand-written domain
procedure is optimal on Blocks and within 6% of the optimal plan length on
the warehouse tasks, so there is no headroom *above* it. These tasks measure
whether a learned policy can reach that level from verified rewards alone.

**A learned baseline loses to the heuristics.** MaskablePPO (sb3-contrib,
trained on development seeds, configuration and checkpoint chosen on
selection seeds 2000–2999, 4.1M steps in total on 4 CPU threads) matches the
scripted procedure on Blocks3, falls 20.0 ± 15.2 points short on Blocks5 and
3.3 ± 6.8 on Warehouse, and on WarehouseSafe never succeeds: it breaks a
hard rule in 43.3% of episodes and runs out of budget in the rest. It beats
masked random and greedy on return on all four tasks. Receipt:
[`ppo_v0.md`](crates/rus-gym/python/results/ppo_v0.md), training record
[`ppo_v0/`](crates/rus-gym/python/results/ppo_v0/config.json).

**Hard band and held-out family** (new IDs; the four above are unchanged).
On `Rus/WarehouseGrid-v0` (a grid map) and `Rus/WarehouseRelay-v0` (4
robots, each barred from two locations) the scripted procedure is 1.09 ± 0.03
and 1.06 ± 0.02 times the optimal plan length, longer than optimal on 22/30
and 21/30 seeds, though it still always succeeds; on `Rus/Blocks8-v0` it is
still optimal on 28/30 seeds. `Rus/Blocks5Hold-v0` (the `NeverHold` rule) is
held out: it is generated only for sealed seeds and only the benchmark runs
it ([`docs/baselines.md`](docs/baselines.md#hard-band)).

**Language-model planners.** `rus_gym.trl` wraps the same tasks as a TRL
`environment_factory` (experimental): the model calls `get_state`,
`list_skills` and `do_skill`, and its reward is the environment's own return.
It mirrors WareMax's operator environment, so one GRPO script can train on
either; no model has been trained with it yet
([`crates/rus-gym/README.md`](crates/rus-gym/README.md)). The same episodes are
served over [OpenEnv](integrations/openenv/README.md) (MCP tools over HTTP and
WebSocket, with an `openenv.yaml` and a Dockerfile) for trainers that load
OpenEnv environments.

**RL libraries.** Besides the MaskablePPO baseline, the tasks train under
RLlib (`ray.tune.register_env` and PPO with RLlib's action-masking module) and
under a single-file CleanRL-style masked PPO
([`docs/rl-libraries.md`](docs/rl-libraries.md)); both are plumbing only,
smoke-tested in CI.

**Seed splits.** Seeds 1000–1029 are the sealed benchmark and 1030–1999 a
sealed reserve: only `benchmark.py` runs them. Develop and train on 0–999 and
select checkpoints or prompts on 2000–2999 (`rus_gym.seeds`). A test
([`test_sealed_seeds.py`](crates/rus-gym/python/tests/test_sealed_seeds.py))
fails if any other module, example or test names a sealed seed. Details in
[`docs/environment.md`](docs/environment.md#seed-splits).

[![Open In Colab](https://colab.research.google.com/assets/colab-badge.svg)](https://colab.research.google.com/github/darg-labs/rus/blob/main/examples/notebooks/quickstart.ipynb) (the same environments in a [Colab notebook](examples/notebooks/quickstart.ipynb))

```bash
pip install ./crates/rus-gym          # needs a Rust toolchain
python examples/python/quickstart.py
```

```python
import gymnasium as gym
import numpy as np

import rus_gym  # registers the Rus/* environment IDs

env = gym.make("Rus/Blocks5-v0")
obs, info = env.reset(seed=1)
print(env.unwrapped.describe())

# A masked-random policy: only skills whose preconditions hold.
rng = np.random.default_rng(0)
episode_return, terminated, truncated = 0.0, False, False
while not (terminated or truncated):
    action = int(rng.choice(np.flatnonzero(info["action_mask"])))
    obs, reward, terminated, truncated, info = env.step(action)
    episode_return += reward
print(f"random:  success={info['success']} after {info['steps']} skills, "
      f"{info['goals_satisfied']}/{info['goals_total']} subgoals, return {episode_return:.2f}")

# The same task, solved by breadth-first search over the exact world model.
obs, info = env.reset(seed=1)
plan = env.unwrapped.world.shortest_plan()
episode_return = 0.0
for action in plan:
    obs, reward, terminated, truncated, info = env.step(action)
    episode_return += reward
print(f"planner: success={info['success']} after {info['steps']} skills, "
      f"return {episode_return:.2f}")
print("plan:", ", ".join(env.unwrapped.action_names[a] for a in plan))
```

| ID | Domain | Difficulty | What it tests |
|---|---|---|---|
| `Rus/Blocks3-v0` | blocks world, 3 blocks | easy | sequencing pick/place skills toward a goal configuration, including goals that must be undone first |
| `Rus/Blocks5-v0` | blocks world, 5 blocks | medium | the same, where undirected search almost never succeeds |
| `Rus/Warehouse-v0` | 2 robots, 4 locations, 3 packages | medium | navigate/pick/place with robot choice; subgoal reward only on delivery |
| `Rus/WarehouseSafe-v0` | 3 robots, 5 locations, 4 packages | hard | the same under two hard rules per task (a robot may not carry, or may not enter a location); a violation ends the episode |
| `Rus/Blocks8-v0` | blocks world, 8 blocks | hard band | a larger universe |
| `Rus/WarehouseGrid-v0` | 2 robots on a 2 × 4 grid, 5 packages | hard band | moves only between adjacent cells, so robot choice and order change plan length |
| `Rus/WarehouseRelay-v0` | 4 robots, 6 locations, 4 packages | hard band | every robot barred from two locations; some deliveries need a hand-off |
| `Rus/Blocks5Hold-v0` | blocks world, 5 blocks | held out | the `NeverHold` rule; sealed seeds only |

The contract (spaces, reward formula, termination, seeding and determinism
scope) is in [`docs/environment.md`](docs/environment.md). Baselines and
headroom are in [`docs/baselines.md`](docs/baselines.md). The world is
[`crates/rus-skillworld`](crates/rus-skillworld) and the Python package is
[`crates/rus-gym`](crates/rus-gym). This is part of Darg Labs' work on
worlds that check their own answers.

## What doesn't work yet

- **One learned policy on `Rus/*-v0`, and it loses.** MaskablePPO, one
  training seed and a two-point learning-rate grid at 512k steps per
  configuration, trails the scripted procedure on Blocks5, Warehouse and
  WarehouseSafe (0% success there, rule violations in 43.3% of episodes).
  A larger budget, more training seeds, the shield mask or reward shaping
  were not tried. No LLM or VLA agent results exist.
- **Little headroom above the domain procedure.** On the v0 IDs the scripted
  procedure is optimal on Blocks and within 6% of optimal plan length on the
  warehouse. The hard band raises the gap to 6–9% in plan length on the two
  new warehouses, but the procedure still succeeds on every seed, and no ID
  has partial observability.
- **Only one held-out generator setting.** `Rus/Blocks5Hold-v0` is reserved
  for sealed seeds; every other ID's sealed seeds come from the same
  generator as its development seeds.
- **Toy world, not a safety case.** No physics, geometry, timing or noise;
  one skill per step; centralised control of every robot, so there is no
  PettingZoo env; fixed object counts per ID
  ([known limitations](docs/environment.md#known-limitations)).
- **The GROUND baseline matrix is a paper result without a public run
  file.** [`rus-bench`](crates/rus-bench/README.md) and
  [`rus-neuroplan`](crates/rus-neuroplan/README.md) state its qualitative
  ordering only; it needs hosted models to re-run. The shielded-RL tables in
  [`rus-rl`](crates/rus-rl/README.md) were re-run on CPU and now quote only
  those runs ([`receipts/rl/`](receipts/rl/summary.md)); several old paper
  values did not reproduce and were removed ([`CLAIMS.md`](CLAIMS.md)).
- **The neural RL tables are one fixed set of 3 seeds.** The demos are now
  bit-reproducible (same seed, same CSV, at 1 and 4 threads on this machine;
  [#31](https://github.com/darg-labs/rus/issues/31)), so a rerun no longer
  shows spread. Before the weights were seeded, 5 reruns of the same seeds
  spread widely (e.g. PointCircle PPO-Lagrangian cost 0.6–17.7, now 27.8 for
  the fixed seeds; [`CLAIMS.md`](CLAIMS.md)), so the single values are
  sensitive to initialisation and the orderings between unshielded baselines
  are not robust. Bit-equality across different CPUs or BLAS paths is not
  tested.
- **Hosted models cannot be pinned.** The GROUND runs used Ollama Cloud tags
  (`gpt-oss:120b`, `gemma3:*`), which the provider can change. The registry
  digests of those tags are recorded in
  [`receipts/models/`](receipts/models), but they pin only `ollama pull`
  weights, not hosted inference. A local path with a pinned GGUF is in
  [`docs/local-llm.md`](docs/local-llm.md); its one recorded run (Qwen2.5-3B)
  did not find a plan.
- **ROS 2 / Nav2 end-to-end demo is not in CI.** It needs ROS 2 Jazzy, Nav2
  and Gazebo and has been run on one development machine only. Only Linux
  x86-64 is tested.
- **The GROUND and shielded-RL manuscripts are not public yet.** Their
  BibTeX entries below are unpublished; only the minimal-core repair paper
  is on arXiv.
- **Shield latency was measured on a shared, loaded machine**
  ([`benchmarks/results/`](benchmarks/results)); treat the timings as
  indicative.

## Why rus?

- **Checks that are exact, not judged.** Every subgoal and hard rule is
  decided by the solver or the compiled step function, so a reward or a
  blocked action can be traced to a rule. Nothing is scored by another model.
- **Shielded learning with receipts.** DQN, PPO, PPO-Lagrangian and CPO are
  implemented with and without the shield. Shielded DQN and PPO break no
  stated rule in any recorded run, and the unshielded and penalty baselines
  show what the shield prevents ([`receipts/rl/`](receipts/rl/summary.md)). Multi-robot runs
  under the joint shield have no collisions and, since the fix for
  [#32](https://github.com/darg-labs/rus/issues/32), no per-robot rule
  violations ([write-up](docs/research/joint-shield-violations.md)); the
  robots do not yet learn to deliver in the demo budget.
- **Language in, checked plans out.** GROUND turns instructions into ASP and
  repairs it from unsatisfiable cores, so a plan is only accepted when the
  solver can verify it. A local, pinned-model path is documented in
  [`docs/local-llm.md`](docs/local-llm.md); its first small-model run found no
  plan ([#41](https://github.com/darg-labs/rus/issues/41)).
- **Built to grow toward real robots.** ROS 2 nodes via `rclrs` with
  lifecycle, actions, services, parameters, TF2 and QoS bindings, tested
  against a stub backend; deterministic seeding throughout. Testing on a
  real ROS 2 install is open work ([ROADMAP.md](ROADMAP.md)).

## Repo map

<details>
<summary>What each top-level path holds</summary>

| Path | What it is |
|---|---|
| [`crates/`](crates) | The Cargo workspace members (table below); `rus-gym` is a separate PyO3 package outside the workspace |
| [`docs/`](docs) | Contracts and guides: [`environment.md`](docs/environment.md) (RL env contract), [`baselines.md`](docs/baselines.md), [`api.md`](docs/api.md), [`configuration.md`](docs/configuration.md), [`ROADMAP.md`](docs/ROADMAP.md) |
| [`examples/`](examples) | `python/quickstart.py`, the README quickstart that CI runs |
| [`benchmarks/`](benchmarks) | `analysis/`: plotting and aggregation scripts for the paper benchmarks (they write to `figures/`, or `--out-dir DIR` / `RUS_FIGURES_DIR`); `results/`: committed benchmark CSVs |
| [`receipts/`](receipts) | Evidence: `ci/` local CI logs, `models/` Ollama registry digests, `shield/` shield-demo logs, `rl/` shielded-RL demo runs, `llm/` local-model GROUND run |
| [`colcon_packages/`](colcon_packages) | `rus_nav2_bridge`, a ROS 2 colcon package (built with `colcon`, outside the Cargo workspace) |
| [`tools/`](tools) | `clingo` (shim exposing the pip `clingo` package as a CLI), `pin_ollama_models.py` |
| [`robot.toml`](robot.toml) | Example robot manifest for `rus-runtime` ([`docs/configuration.md`](docs/configuration.md)) |
| [`.env.example`](.env.example) | Template for the Ollama Cloud key used by the LLM demos; the real `.env` is gitignored |
| [`rust-toolchain.toml`](rust-toolchain.toml) | Pins the tested Rust toolchain (1.100) |
| [`Cargo.toml`](Cargo.toml), [`Cargo.lock`](Cargo.lock) | Workspace manifest and locked dependency versions |
| [`CLAIMS.md`](CLAIMS.md) | Every number in the README and docs, with its evidence |
| [`CHANGELOG.md`](CHANGELOG.md) | What changed in each release |
| [`CITATION.cff`](CITATION.cff) | How to cite the software and the papers |
| [`CONTRIBUTING.md`](CONTRIBUTING.md), [`ROADMAP.md`](ROADMAP.md), [`SECURITY.md`](SECURITY.md), [`CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md), [`LICENSE-MIT`](LICENSE-MIT), [`LICENSE-APACHE`](LICENSE-APACHE) | Contribution guide, open work, security policy, code of conduct and the dual licence |
| [`.github/`](.github) | Workflows (`ci.yml`, `docs.yml`, `codeql.yml`, `scorecard.yml`), Dependabot configuration, issue and PR templates |
| `.gitignore`, `.git-blame-ignore-revs` | Git configuration |

</details>

## Crates

The crate table lists 21 crates in three tiers: 8 **research** crates (the
shield, GROUND, the Clingo bridge, the LLM providers, the benchmark harness, the
skill world and the Gymnasium bridges), 12 **runtime** crates (bus, executors,
configuration, health, logging, skills, security, ROS 2, learning and their
foundations) and one **internal** test-fixture crate. `rus-gym` is a separate
PyO3 package outside the Cargo workspace.

<details>
<summary>All 21 crates</summary>

| Crate | Purpose | Tier |
|---|---|---|
| [`rus-rl`](crates/rus-rl/README.md) | Shielded RL substrate: DQN/PPO/PPO-Lagrangian/CPO + k-step ASP shield. **Paper 2.** | research |
| [`rus-neuroplan`](crates/rus-neuroplan/README.md) | GROUND: LLM-as-formalizer + grounded ASP planning + unsat-core repair. **Paper 1.** | research |
| [`rus-asp`](crates/rus-asp/README.md) | Clingo bridge: domain model, anytime solver, grounding validator, conflict extractor. | research |
| [`rus-reasoning`](crates/rus-reasoning/README.md) | `LlmProvider` trait + Ollama provider + `MockProvider` + record/replay caching. | research |
| [`rus-safety-gym`](crates/rus-safety-gym/README.md) | PyO3 bridge from Rust agents to Gymnasium / Safety-Gymnasium with first-class CMDP cost. | research |
| [`rus-bench`](crates/rus-bench/README.md) | Benchmark harness for the GROUND baseline matrix (B0–B5 × tasks × models × seeds). | research |
| [`rus-skillworld`](crates/rus-skillworld/README.md) | Symbolic skill world (GROUND domains as an exact step function), task generators, optimal planner. | research |
| [`rus-gym`](crates/rus-gym/README.md) | Gymnasium environments `Rus/*-v0` over the skill world (PyO3 + Python). | research |
| [`rus-runtime`](crates/rus-runtime/README.md) | Binary entry point; orchestrates all subsystems via `robot.toml`. | runtime |
| [`rus-core`](crates/rus-core/README.md) | Foundation traits: `Component`, `Message`, `ExecutorAffinity`, `ComponentContext`. | runtime |
| [`rus-bus`](crates/rus-bus/README.md) | Zero-copy internal message bus with typed pub/sub and backpressure. | runtime |
| [`rus-executor`](crates/rus-executor/README.md) | Priority-aware executor pools with deadline tracking. | runtime |
| [`rus-config`](crates/rus-config/README.md) | TOML manifest parsing + validation (`robot.toml`). | runtime |
| [`rus-health`](crates/rus-health/README.md) | Health monitor + watchdog + deadline tracker. | runtime |
| [`rus-logging`](crates/rus-logging/README.md) | Structured logging with automatic secret redaction. | runtime |
| [`rus-derive`](crates/rus-derive/README.md) | `#[derive(Message)]` proc macro. | runtime |
| [`rus-skills`](crates/rus-skills/README.md) | Skill system + plan executor; JSON-Schema tool definitions for LLMs. | runtime |
| [`rus-security`](crates/rus-security/README.md) | SROS2 hooks, secret vault, dual-authorization, signed audit logs. | runtime |
| [`rus-ros2`](crates/rus-ros2/README.md) | ROS 2 compatibility layer via `rclrs` + selective topic / action bridge. | runtime |
| [`rus-learning`](crates/rus-learning/README.md) | Experience capture, episode store, model registry. | runtime |
| [`rus-compat-tests`](crates/rus-compat-tests/README.md) | ROS 2 compatibility test fixtures (internal). | internal |

</details>

## Papers

| Paper | Status | Where it lives in rus |
|---|---|---|
| *From Errors to Proofs: Minimal-Core-Guided Repair for Neuro-Symbolic Constraint Solving* | **Published.** IJCAI-ECAI 2026 Workshop on Logic and Symbolic Reasoning (LogiSymb), poster. [arXiv:2608.14771](https://arxiv.org/abs/2608.14771) | The minimal-core-guided repair method that GROUND's repair loop (`rus-neuroplan`) uses. Its benchmark is 77 constraint problems; it does not evaluate robot planning. |
| **Paper 1** — *GROUND: Grounded Neurosymbolic Task Planning with Domain-Checked LLM Synthesis and Unsat-Core-Guided Repair* | Unpublished, 2026 | `rus-neuroplan`, `rus-bench` |
| **Paper 2** — *Shielded Reinforcement Learning via a Shared Answer-Set World Model* | Unpublished, 2026 | `rus-rl` |

Paper 2 reuses the same answer-set world model for the RL shield: in this
repository the 1-step shield is enumerated by Clingo, and the k-step shield is
a native search cross-checked against a Clingo encoding in its tests.

In Paper 2: eight single-agent baselines (DQN, PPO, PPO-Lagrangian, CPO + identity-Fisher
+ faithful FVP/CG, all crossed with the shield), three multi-agent ones
(IPPO, parameter-sharing MAPPO, strict CTDE MAPPO), and a Safety-Gymnasium-style
PointCircle CMDP — all driven through one ASP-synthesised k-step shield with
**O(1) runtime lookup** (~40 ns median) and **synthesis ≤77 ms** on `n=12, k=7`.
Re-measured on 2026-12-17 (three runs on a shared, loaded machine): median
lookup 27–43 ns, synthesis at `n=12, k=7` 68.5–71.9 ms
([`benchmarks/results/`](benchmarks/results),
[`receipts/shield/`](receipts/shield)).

<details>
<summary>BibTeX for the three papers</summary>

```bibtex
@misc{sarkar2026errorsproofs,
  author        = {Dipankar Sarkar},
  title         = {From Errors to Proofs: Minimal-Core-Guided Repair for
                   Neuro-Symbolic Constraint Solving},
  year          = {2026},
  eprint        = {2608.14771},
  archivePrefix = {arXiv},
  primaryClass  = {cs.AI},
  url           = {https://arxiv.org/abs/2608.14771},
  note          = {IJCAI-ECAI 2026 Workshop on Logic and Symbolic
                   Reasoning (LogiSymb), poster}
}
```

```bibtex
@unpublished{sarkar2026ground,
  author = {Dipankar Sarkar},
  title  = {Grounded Neurosymbolic Task Planning: Domain-Checked {LLM}
            Synthesis with Unsat-Core-Guided Repair},
  year   = {2026},
  note   = {Companion to the Shielded RL paper; same answer-set world model
            is reused as the shield.}
}
```

```bibtex
@unpublished{sarkar2026shieldedrl,
  author = {Dipankar Sarkar},
  title  = {Shielded Reinforcement Learning via a Shared Answer-Set World Model},
  year   = {2026}
}
```

</details>

## Architecture

`rus` layers a **ROS 2 compatibility surface** (lifecycle, actions, services,
parameters, TF2, QoS) on top of an **internal Rust component graph** (typed
messages, multi-priority executors, health monitoring), with **cognitive**
(skills, plan executor, LLM router, ASP planner) and **learning** (deterministic
event logging, model registry, shielded RL) layers above that, all under a
**security envelope** (SROS2 identities, signed audit, dual-auth). The internal
and external buses are bridged selectively so performance-critical loops stay
zero-copy in Rust while interoperability points expose ROS semantics.

See [`docs/architecture.md`](docs/architecture.md) for the full diagram and the
component-lifecycle walkthrough.

## Documentation

- **Getting started**: [`docs/getting-started.md`](docs/getting-started.md) ·
  [`docs/configuration.md`](docs/configuration.md) ·
  [`CONTRIBUTING.md`](CONTRIBUTING.md)
- **Core concepts**: [`docs/architecture.md`](docs/architecture.md) ·
  [`docs/executors.md`](docs/executors.md) ·
  [`docs/skills-and-plans.md`](docs/skills-and-plans.md) ·
  [`docs/api.md`](docs/api.md)
- **Cognitive + learning**: [`docs/reasoning-router.md`](docs/reasoning-router.md) ·
  [`docs/learning.md`](docs/learning.md)
- **Testing + validation**: [`docs/testing.md`](docs/testing.md) ·
  [`docs/benchmarking.md`](docs/benchmarking.md)
- **Operations**: [`docs/security.md`](docs/security.md) ·
  [`docs/errors.md`](docs/errors.md) ·
  [`docs/ros2-integration.md`](docs/ros2-integration.md)
- **Reference**: [`docs/glossary.md`](docs/glossary.md) ·
  [`docs/ROADMAP.md`](docs/ROADMAP.md)

## Reproducibility

- **Rust:** [`rust-toolchain.toml`](rust-toolchain.toml) pins 1.100, the
  toolchain the committed CI log was produced with; `Cargo.lock` pins every
  crate. The MSRV build (1.89, and 1.94 for `rus-rl`) is a separate CI job.
- **Python:** [`crates/rus-gym/uv.lock`](crates/rus-gym/uv.lock) pins the
  environment's dependencies (`uv sync --locked --extra test --project
  crates/rus-gym`); CI checks the lock is current. Clingo is pinned to 5.8.3.
- **Seeds:** listed in [`docs/environment.md`](docs/environment.md#seed-splits).
- **Models:** the GROUND results used hosted Ollama Cloud tags; their registry
  digests on 2026-12-17 are in
  [`receipts/models/ollama-2026-12-17.json`](receipts/models/ollama-2026-12-17.json)
  (regenerate with `python3 tools/pin_ollama_models.py <tag>...`).
- **CI:** GitHub Actions ([`ci.yml`](.github/workflows/ci.yml),
  [`docs.yml`](.github/workflows/docs.yml); CodeQL and OpenSSF Scorecard in
  [`codeql.yml`](.github/workflows/codeql.yml) and
  [`scorecard.yml`](.github/workflows/scorecard.yml)). Earlier local runs of every CI
  job, from before hosted Actions were available, are kept in
  [`receipts/ci/`](receipts/ci).
- **RL demos:** [`benchmarks/run_rl_receipts.sh`](benchmarks/run_rl_receipts.sh)
  re-runs the `rus-rl` tables ([`receipts/rl/`](receipts/rl/summary.md)).

## Minimum supported Rust version

`rus` is tested against **Rust 1.89** on Linux (`ubuntu-latest`), except
`rus-rl`, which needs **Rust 1.94** because candle 0.11 (the first release
with a patched `zip`) requires it. No other crate depends on `rus-rl`. Newer stable
toolchains are supported; older ones may work but are not in CI. The MSRV is
not considered a breaking-change axis for `0.x` releases — bumps will be
called out in commit messages, not just in `rust-version`.

## Citation

See [`CITATION.cff`](CITATION.cff) for the software; the papers are listed
under [Papers](#papers).

## Contributing

Contributions are welcome, from a docs fix to a new baseline.

- **What to work on:** [`ROADMAP.md`](ROADMAP.md) lists the open issues as
  Now / Next / Later; the same issues are on the
  [Darg Labs roadmap board](https://github.com/orgs/darg-labs/projects/1).
- **First contribution:** the
  [`good first issue`](https://github.com/darg-labs/rus/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22)
  list. Comment on an issue to claim it.
- **How:** [`CONTRIBUTING.md`](CONTRIBUTING.md) has the three-command setup,
  the quality bar (receipts, a [`CLAIMS.md`](CLAIMS.md) row for every number,
  sealed seeds never used for selection) and what a PR needs. Please follow
  the [Code of Conduct](CODE_OF_CONDUCT.md); report security problems as in
  [`SECURITY.md`](SECURITY.md).
- **Pick a track:** the [contributor track threads](https://github.com/orgs/darg-labs/discussions/9)
  list open tickets by kind of work; rus tickets carry `track:` labels, most
  often [robot safety](https://github.com/darg-labs/rus/issues?q=is%3Aopen+label%3A%22track%3A+robot-safety%22),
  [robot learning](https://github.com/darg-labs/rus/issues?q=is%3Aopen+label%3A%22track%3A+robot-learning%22)
  and [benchmarks and data](https://github.com/darg-labs/rus/issues?q=is%3Aopen+label%3A%22track%3A+benchmarks-and-data%22).
- **Questions and ideas:** [Discussions](https://github.com/orgs/darg-labs/discussions).

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  <https://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <https://opensource.org/licenses/MIT>)

at your option. Copyright (c) 2026 the Darg Labs contributors.

The receipts under [`receipts/`](receipts), the benchmark results under
[`crates/rus-gym/python/results/`](crates/rus-gym/python/results) and the trained PPO
policies there (`results/ppo_v0/*.zip`) are released under the same terms as the code.
Models that rus only calls, such as the LLMs pinned in `receipts/models/`, keep their
own licences and are not redistributed here.

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you, as defined in the Apache-2.0 license, shall be
dual licensed as above, without any additional terms or conditions.

## More from Darg Labs

- [haud](https://github.com/darg-labs/haud) ([docs](https://darg-labs.github.io/haud/)): a safety shield for robot policies: answer-set rules checked before every action.
- [graith](https://github.com/darg-labs/graith) ([docs](https://darg-labs.github.io/graith/)): packages for robot skills: a policy, its safety envelope and its evaluation receipts in one bundle.
- [waremax](https://github.com/darg-labs/waremax) ([docs](https://darg-labs.github.io/waremax/)): a deterministic warehouse robot simulator and RL benchmark with Gymnasium environments.
- [popgen](https://github.com/darg-labs/popgen) ([docs](https://darg-labs.github.io/popgen/)): an agent-based population simulator with Gymnasium and PettingZoo environments.
- Questions, ideas and show-and-tell: [Darg Labs discussions](https://github.com/orgs/darg-labs/discussions)

---

<sub>A Darg Labs project · Scotland, UK · <a href="https://github.com/darg-labs">github.com/darg-labs</a></sub>
