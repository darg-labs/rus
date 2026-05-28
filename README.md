# Rust ROS-Compatible Runtime

A single Rust binary that speaks ROS 2 natively while running a safer, faster, and more opinionated robotics runtime internally. The goal is to keep every ROS 2 tool, driver, and third-party node working unchanged while unlocking modern DX, deterministic performance, and first-class cognitive/learning capabilities.

## Why this exists

Robotics teams routinely hit the same limits: DDS overhead on high-rate sensors, sprawling multi-package deployments, fragile launch graphs, and difficulty mixing modern AI capabilities with safety-critical control. This runtime reframes the problem:

- **ROS 2 on the outside** – lifecycle-compliant nodes, services, actions, tf, rosbag, and tooling all work exactly as expected.
- **Rust on the inside** – zero-copy internal bus, typed components, structured logging, and strict concurrency.
- **Cognitive & learning layers** – skills, planners, LLM/SLM/ASP routing, and continuous improvement are baked in rather than bolted on.

## Current Status

**Foundation phases** ✅ — Core Infrastructure, ROS 2 compat surface, Skills/Plans,
Reasoning Router, ASP Integration, Continuous Learning.

**Research program built on top** (see [`ROADMAP.md`](ROADMAP.md) and
[`../rus-paper`](../rus-paper)):
- **GROUND** ✅ — closed-loop LLM ↔ ASP planning with domain-checked grounding and
  unsat-core-guided repair (`rus-neuroplan`); benchmark harness with 5 baselines
  (`rus-bench`); uniform 5-model × 11-task matrix collected. Paper 1 drafted.
- **Shielded RL** ✅ — deterministic RL with an ASP-synthesized real-time safety
  shield (`rus-rl`); zero hard-constraint violations during training. Paper 2 in
  progress.
- **Determinism & certificates** ✅ — caching LLM provider (record/replay) and
  self-verifying plan certificates.
- **ROS 2 integration** 🚧 — Jazzy + Nav2 installed, `r2r` Rust bindings build;
  end-to-end Nav2 demo gated on `ros2_rust`/rclrs migration (see
  [`docs/ros2-integration.md`](docs/ros2-integration.md)).

**500+ tests passing** across all crates; the GROUND pipeline runs live against
open-weight models via Ollama Cloud.

## Roadmap

See **[ROADMAP.md](ROADMAP.md)** for the complete implementation plan organized into 9 phases:

| Phase | Focus | Status | Key Milestone |
|-------|-------|--------|---------------|
| 1 | Core Infrastructure | ✅ | Runtime with component execution |
| 2 | ROS 2 Compatibility | ✅ | All compatibility tests pass |
| 3 | Skills & Plans | ✅ | Task execution via ROS actions |
| 4 | Security | ⬜ | Production-ready hardening |
| 5 | Reasoning Router | ✅ | Multi-backend LLM/SLM routing |
| 6 | ASP Integration | ✅ | Constraint-satisfying planning |
| 7 | Continuous Learning | ✅ | Experience capture and model deployment |
| 8 | Tooling | ⬜ | Developer tools and examples |
| 9 | Validation | ⬜ | Benchmarks and proof of claims |

## Crates

| Crate | Description |
|-------|-------------|
| `rus-runtime` | Main binary and runtime orchestration |
| `rus-core` | Component trait, messages, context |
| `rus-bus` | Zero-copy internal message bus |
| `rus-executor` | Priority-based executor pools |
| `rus-config` | Manifest parsing (`robot.toml`) |
| `rus-health` | Health monitoring, watchdogs, deadlines |
| `rus-logging` | Structured logging with secret redaction |
| `rus-derive` | Procedural macros for Message trait |
| `rus-ros2` | ROS 2 compatibility bridge |
| `rus-skills` | Skill system and plan execution |
| `rus-security` | Security primitives, audit logging, authorization |
| `rus-reasoning` | LLM provider abstraction; Anthropic, **Ollama Cloud**, Mock, and a record/replay **CachingProvider** for reproducible runs |
| `rus-asp` | Answer Set Programming integration (Clingo): domain model, anytime solver, **domain-checked grounding**, **unsat-core/conflict extraction**, independent plan validator |
| `rus-neuroplan` | **GROUND**: closed-loop neurosymbolic planner (LLM synthesis → grounding-check → anytime ASP → unsat-core repair → validate → self-verifying certificate) |
| `rus-bench` | Benchmark harness: domains (blocksworld, multi-robot warehouse) + tasks (gold problems) + baselines B0/B2/B3/B4/B5 + JSONL output; analysis scripts emit LaTeX into `../rus-paper` |
| `rus-rl` | **Shielded RL**: deterministic gridworld + tabular Q-learner + ASP-synthesized real-time safety shield (zero training violations) |
| `rus-learning` | Experience capture, episode storage, model registry |
| `rus-compat-tests` | ROS 2 compatibility test suite |

## High-level architecture

1. **Internal Component Graph** – Rust components exchange strongly typed messages over an in-process bus with real-time executors, health monitoring, and watchdogs.
2. **ROS 2 Compatibility Surface** – a dedicated module mirrors topics, services, parameters, actions, and lifecycle state so external nodes simply see another ROS participant.
3. **Cognitive Layer** – typed skills, tool-aware model orchestrator, plan executor, and a router that selects between LLMs, SLMs, and ASP based on the task.
4. **Learning Layer** – deterministic event logging, offline/online dataset builders, versioned model/artifact loading, and sandboxed evaluation paths.
5. **Safety & Security Envelope** – SROS2 identities, secret rotation, audit logging, and configurable guardrails on every skill invocation.

The internal and external buses are bridged selectively: performance-critical loops stay internal, while required interoperability points are exported with ROS semantics.

## Document map

### Getting started

- `docs/getting-started.md` – installation, quick start, and first skill invocation.
- `docs/configuration.md` – complete `robot.toml` schema and configuration reference.
- `CONTRIBUTING.md` – how to contribute code, documentation, and bug reports.

### Core concepts

- `docs/architecture.md` – component model, ROS lifecycle/action support, topic bridging, and deployment topology.
- `docs/executors.md` – executor hierarchy, priority scheduling, deadline monitoring, and resource quotas.
- `docs/skills-and-plans.md` – canonical schemas for skills, plans, feedback, and cancellation semantics shared by LLM, ASP, and executors.
- `docs/api.md` – formal trait definitions for Component, Skill, and reasoning types.

### Cognitive & learning

- `docs/reasoning-router.md` – mixture-of-experts routing rules, ASP domain governance, and hybrid planning flows.
- `docs/learning.md` – logging formats, resource isolation, dataset building, and rollout controls for continuously learned models.

### Testing & validation

- `docs/testing.md` – **compatibility test suite** ensuring ROS 2 interoperability (graph, lifecycle, actions, services, rosbag, tooling).
- `docs/benchmarking.md` – reproducible methodology for performance, stability, and DX comparisons against stock ROS 2 stacks.

### Operations & security

- `docs/security.md` – identity, key management, policy distribution, and runtime hardening requirements.
- `docs/errors.md` – error codes, propagation, recovery strategies, and debugging.

### Reference

- `docs/glossary.md` – definitions of key terms used throughout the documentation.

Start with `docs/getting-started.md` for a quick introduction, then `docs/architecture.md` for the mental model, and branch into other documents for deeper concerns.
