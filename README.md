# rus — neurosymbolic robotics runtime in Rust

**rus lets a robot take plans from a language model and actions from a learning policy while a solver checks every step against hard safety rules.**

[![CI](https://github.com/darg-labs/rus/actions/workflows/ci.yml/badge.svg)](https://github.com/darg-labs/rus/actions/workflows/ci.yml)
[![docs](https://github.com/darg-labs/rus/actions/workflows/docs.yml/badge.svg)](https://skelf-labs.github.io/rus/)
[![MSRV](https://img.shields.io/badge/MSRV-1.89-orange.svg)](#minimum-supported-rust-version)
[![License](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue.svg)](#license)
[![Rust](https://img.shields.io/badge/rust-1.100-orange.svg)](rust-toolchain.toml)
[![ROS 2](https://img.shields.io/badge/ROS%202-Jazzy-22314e.svg)](https://docs.ros.org/en/jazzy/)

> **Headline result.** On `Rus/WarehouseSafe-v0`, masked random breaks a hard
> rule in 100% of episodes and a constraint-blind scripted policy succeeds in
> only 36.7 ± 18.3% of them (violating a rule in 63.3%), while the rule-reading
> domain procedure and the exact planner succeed in 100% (30 sealed benchmark
> seeds, 1000–1029, mean ± 95% CI). Receipt:
> [`baselines_v0.md`](crates/rus-gym/python/results/baselines_v0.md), raw rows
> in [`baselines_v0.csv`](crates/rus-gym/python/results/baselines_v0.csv).
> Every number in this README has a row in [`CLAIMS.md`](CLAIMS.md); the local
> CI logs are in [`receipts/ci/`](receipts/ci).

Under the hood, rus is a ROS 2-compatible robotics runtime in Rust that unifies
a real-time internal component bus, an Answer-Set-Programming (ASP) planner
driven by an LLM, and a constructively safe reinforcement-learning substrate,
all in one Cargo workspace.

`rus` exists to let robotics teams use **modern AI capabilities (LLMs, neurosymbolic
planning, safe RL) without giving up the safety, determinism, and ROS 2 interoperability**
that production robots need. Every cognitive subsystem is grounded in a shared
formal world model: the same Answer-Set Program that drives the planner
(`rus-neuroplan`) also synthesises the runtime safety shield over RL policies
(`rus-rl`). The runtime side is a zero-copy internal bus, priority-aware executors,
SROS2-compatible security, and a transparent compatibility layer that exposes
internal topics / services / actions to stock ROS 2 nodes.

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

Every task separates random from the best baseline. A hand-written domain
procedure is optimal on Blocks and within 6% of the optimal plan length on
the warehouse tasks, so there is no headroom *above* it. These tasks measure
whether a learned policy can reach that level from verified rewards alone. No
learned policy has been evaluated yet.

**Seed splits.** Seeds 1000–1029 are the sealed benchmark and 1030–1999 a
sealed reserve: only `benchmark.py` runs them. Develop and train on 0–999 and
select checkpoints or prompts on 2000–2999 (`rus_gym.seeds`). A test
([`test_sealed_seeds.py`](crates/rus-gym/python/tests/test_sealed_seeds.py))
fails if any other module, example or test names a sealed seed. Details in
[`docs/environment.md`](docs/environment.md#seed-splits).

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

The contract (spaces, reward formula, termination, seeding and determinism
scope) is in [`docs/environment.md`](docs/environment.md). Baselines and
headroom are in [`docs/baselines.md`](docs/baselines.md). The world is
[`crates/rus-skillworld`](crates/rus-skillworld) and the Python package is
[`crates/rus-gym`](crates/rus-gym). This is part of Skelf Labs' work on
worlds that check their own answers.

## What doesn't work yet

- **No learned policy on `Rus/*-v0`.** Only masked random, greedy, scripted
  and planner baselines have been run. No PPO, LLM or VLA agent results exist.
- **No headroom above the domain procedure.** The scripted procedure is
  optimal on Blocks and within 6% of the optimal plan length on the warehouse
  tasks, so these tasks do not separate strong planners from each other.
- **The sealed seeds come from the same generators as the development seeds.**
  No held-out generator setting (a larger universe, the `NeverHold` rule, a
  new task family) has been reserved for evaluation yet.
- **Toy world, not a safety case.** No physics, geometry, timing or noise;
  one skill per step; centralised control of every robot, so there is no
  PettingZoo env; fixed object counts per ID
  ([known limitations](docs/environment.md#known-limitations)).
- **Paper results without committed run files.** The GROUND baseline matrix
  ([`rus-bench`](crates/rus-bench/README.md)) and most of the shielded-RL
  tables in [`rus-rl`](crates/rus-rl/README.md) have no run files in git, so
  [`CLAIMS.md`](CLAIMS.md) marks them "receipt pending". The GROUND table in
  [`rus-neuroplan`](crates/rus-neuroplan/README.md) is qualitative.
- **Hosted models cannot be pinned.** The GROUND runs used Ollama Cloud tags
  (`gpt-oss:120b`, `gemma3:*`), which the provider can change. The registry
  digests of those tags are recorded in
  [`receipts/models/`](receipts/models), but they pin only `ollama pull`
  weights, not hosted inference.
- **ROS 2 / Nav2 end-to-end demo is not in CI.** It needs ROS 2 Jazzy, Nav2
  and Gazebo and has been run on one development machine only. Only Linux
  x86-64 is tested.
- **The GROUND and shielded-RL manuscripts are not public yet.** Their
  BibTeX entries below are unpublished; only the minimal-core repair paper
  is on arXiv.
- **Shield latency was measured on a shared, loaded machine**
  ([`benchmarks/results/`](benchmarks/results)); treat the timings as
  indicative. The paper's figure script writes to the unpublished paper
  repository, outside this one.

## Why rus?

- **Real-time and deterministic.** Multi-priority executor pools, SplitMix64-seeded
  exploration, deadline-tracked watchdogs, and a zero-copy internal bus. Safe-by-construction
  shielding means policies hit zero hard-constraint violations during training, every run
  (asserted by tests in `rus-rl`; see [`CLAIMS.md`](CLAIMS.md)).
- **Neurosymbolic, not just LLM-wrapped.** `rus-neuroplan` runs an LLM-as-formalizer
  loop with domain-checked grounding and unsat-core-guided repair against the Clingo
  ASP solver — natural language in, certified plans out. Same world model carries
  natural-language safety rules into the RL shield.
- **ROS 2 native, not bolted-on.** ROS 2-compatible nodes via `rclrs`; lifecycle,
  actions, services, parameters, TF2, rosbag, and QoS all behave as expected.
  End-to-end Nav2 + Gazebo TurtleBot 4 demo, run on one development machine
  (not in CI).
- **Research-grade evaluation.** Two papers (GROUND and Shielded RL) with
  benchmark harnesses, baseline matrices, and headline numbers in the crate
  READMEs. Not every paper number has a committed run file yet; see
  [What doesn't work yet](#what-doesnt-work-yet).

## Quickstart

```bash
git clone https://github.com/darg-labs/rus.git
cd rus
cargo build --workspace
cargo test --workspace --lib
```

Run the **shielded RL** demo (Paper 2 — tabular Q-learning on a 6×6 hazard
grid: 98 training-time violations unshielded, **zero** under the shield;
[receipt](receipts/shield/shield_demo-2026-12-17.log)):

```bash
cargo run --release -p rus-rl --example shield_demo
```

Run the **GROUND** neurosymbolic planner against an LLM (Paper 1 — drop your
Ollama Cloud key in `.env`, then):

```bash
cargo run -p rus-neuroplan --example ground_demo
```

Run **NL→Shield** end-to-end (Paper 2 §3.5 — natural-language safety rule →
ASP constraint → live shield synthesis):

```bash
cargo run --release -p rus-rl --example nl_to_shield_demo
```

## Repo map

| Path | What it is |
|---|---|
| [`crates/`](crates) | The Cargo workspace members (table below); `rus-gym` is a separate PyO3 package outside the workspace |
| [`docs/`](docs) | Contracts and guides: [`environment.md`](docs/environment.md) (RL env contract), [`baselines.md`](docs/baselines.md), [`api.md`](docs/api.md), [`configuration.md`](docs/configuration.md), [`ROADMAP.md`](docs/ROADMAP.md) |
| [`examples/`](examples) | `python/quickstart.py`, the README quickstart that CI runs |
| [`benchmarks/`](benchmarks) | `analysis/`: plotting and aggregation scripts for the paper benchmarks; `results/`: committed benchmark CSVs |
| [`receipts/`](receipts) | Evidence: `ci/` local CI logs, `models/` Ollama registry digests, `shield/` shield-demo logs |
| [`colcon_packages/`](colcon_packages) | `rus_nav2_bridge`, a ROS 2 colcon package (built with `colcon`, outside the Cargo workspace) |
| [`tools/`](tools) | `clingo` (shim exposing the pip `clingo` package as a CLI), `pin_ollama_models.py` |
| [`robot.toml`](robot.toml) | Example robot manifest for `rus-runtime` ([`docs/configuration.md`](docs/configuration.md)) |
| [`.env.example`](.env.example) | Template for the Ollama Cloud key used by the LLM demos; the real `.env` is gitignored |
| [`rust-toolchain.toml`](rust-toolchain.toml) | Pins the tested Rust toolchain (1.100) |
| [`Cargo.toml`](Cargo.toml), [`Cargo.lock`](Cargo.lock) | Workspace manifest and locked dependency versions |
| [`CLAIMS.md`](CLAIMS.md) | Every number in the README and docs, with its evidence |
| [`CITATION.cff`](CITATION.cff) | How to cite the software and the papers |
| [`CONTRIBUTING.md`](CONTRIBUTING.md), [`LICENSE-MIT`](LICENSE-MIT), [`LICENSE-APACHE`](LICENSE-APACHE) | Contribution guide and the dual licence |
| [`.github/`](.github) | CI workflows (`ci.yml`, `docs.yml`), issue and PR templates |
| `.gitignore`, `.git-blame-ignore-revs` | Git configuration |

## Crates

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

## Papers

### Published — From Errors to Proofs: Minimal-Core-Guided Repair

> Sarkar, D. *From Errors to Proofs: Minimal-Core-Guided Repair for
> Neuro-Symbolic Constraint Solving.* IJCAI-ECAI 2026 Workshop on Logic and
> Symbolic Reasoning (LogiSymb), poster. 2026.
> [arXiv:2608.14771](https://arxiv.org/abs/2608.14771)

The published paper on the minimal-core-guided repair method that GROUND's
repair loop (`rus-neuroplan`) uses. Its benchmark is 77 constraint problems;
it does not evaluate robot planning.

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

### Paper 1 — GROUND: Grounded Neurosymbolic Task Planning

> Sarkar, D. *GROUND: Grounded Neurosymbolic Task Planning with Domain-Checked
> LLM Synthesis and Unsat-Core-Guided Repair.* 2026.

The same answer-set world model is reused as the shield in Paper 2, making the
"shared world model" claim empirical, not asserted.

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

### Paper 2 — Shielded RL via a Shared Answer-Set World Model

> Sarkar, D. *Shielded Reinforcement Learning via a Shared Answer-Set World Model.* 2026.

Eight single-agent baselines (DQN, PPO, PPO-Lagrangian, CPO + identity-Fisher
+ faithful FVP/CG, all crossed with the shield), three multi-agent ones
(IPPO, parameter-sharing MAPPO, strict CTDE MAPPO), and a Safety-Gymnasium-style
PointCircle CMDP — all driven through one ASP-synthesised k-step shield with
**O(1) runtime lookup** (~40 ns median) and **synthesis ≤77 ms** on `n=12, k=7`.
Re-measured on 2026-12-17 (three runs on a shared, loaded machine): median
lookup 27–43 ns, synthesis at `n=12, k=7` 68.5–71.9 ms
([`benchmarks/results/`](benchmarks/results),
[`receipts/shield/`](receipts/shield)).

```bibtex
@unpublished{sarkar2026shieldedrl,
  author = {Dipankar Sarkar},
  title  = {Shielded Reinforcement Learning via a Shared Answer-Set World Model},
  year   = {2026}
}
```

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

## Contributing

Pull requests and issues are welcome. See [`CONTRIBUTING.md`](CONTRIBUTING.md)
for the workflow (branch model, commit format, review criteria) and
[`.github/PULL_REQUEST_TEMPLATE.md`](.github/PULL_REQUEST_TEMPLATE.md) for
the per-PR checklist. The `.github/ISSUE_TEMPLATE/` directory carries the
bug-report and feature-request forms.

## Reproducibility

- **Rust:** [`rust-toolchain.toml`](rust-toolchain.toml) pins 1.100, the
  toolchain the committed CI log was produced with; `Cargo.lock` pins every
  crate. The MSRV build (1.89) is a separate CI job.
- **Python:** [`crates/rus-gym/uv.lock`](crates/rus-gym/uv.lock) pins the
  environment's dependencies (`uv sync --locked --extra test --project
  crates/rus-gym`); CI checks the lock is current. Clingo is pinned to 5.8.3.
- **Seeds:** listed in [`docs/environment.md`](docs/environment.md#seed-splits).
- **Models:** the GROUND results used hosted Ollama Cloud tags; their registry
  digests on 2026-12-17 are in
  [`receipts/models/ollama-2026-12-17.json`](receipts/models/ollama-2026-12-17.json)
  (regenerate with `python3 tools/pin_ollama_models.py <tag>...`).
- **CI:** hosted Actions are blocked for this private repository, so local runs
  of every CI job are saved in [`receipts/ci/`](receipts/ci).

## Citation

See [`CITATION.cff`](CITATION.cff) for the software; the papers are listed
under [Papers](#papers).

## Minimum supported Rust version

`rus` is tested against **Rust 1.89** on Linux (`ubuntu-latest`). Newer stable
toolchains are supported; older ones may work but are not in CI. The MSRV is
not considered a breaking-change axis for `0.x` releases — bumps will be
called out in commit messages, not just in `rust-version`.

## License

Licensed under either of

- **Apache License, Version 2.0** ([LICENSE-APACHE](LICENSE-APACHE) or
  <https://www.apache.org/licenses/LICENSE-2.0>)
- **MIT License** ([LICENSE-MIT](LICENSE-MIT) or
  <https://opensource.org/licenses/MIT>)

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in `rus` by you, as defined in the Apache-2.0 license, shall be
dual-licensed as above, without any additional terms or conditions.
