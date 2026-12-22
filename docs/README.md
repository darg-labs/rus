# `rus` documentation

A reading guide to the `docs/` directory, grouped by audience and task.
See the [root README](../README.md) for the public-facing project page and
each crate's `README.md` for crate-level surface.

## Getting started

| File | What it covers |
|---|---|
| [`getting-started.md`](getting-started.md) | Installation (Rust 1.89+, ROS 2 Jazzy, Clingo), `cargo build`, first skill invocation. |
| [`configuration.md`](configuration.md) | Complete `robot.toml` schema reference with worked examples. |
| [`ROADMAP.md`](ROADMAP.md) | 9-phase implementation plan with status (foundation phases ✅, papers ✅, tooling 🚧). |
| Root [`CONTRIBUTING.md`](../CONTRIBUTING.md) | Branch model, commit format, code style, review criteria. |

## Core concepts

| File | What it covers |
|---|---|
| [`architecture.md`](architecture.md) | Component model, ROS lifecycle/action support, topic bridging, deployment topology. |
| [`executors.md`](executors.md) | The five executor pools, priority scheduling, deadline monitoring, resource quotas. |
| [`skills-and-plans.md`](skills-and-plans.md) | Canonical schemas for skills, plans, feedback, and cancellation semantics. |
| [`api.md`](api.md) | Formal trait definitions for `Component`, `Skill`, and reasoning types. |
| [`glossary.md`](glossary.md) | Definitions of key terms (Component, Skill, Action, Plan, ASP, …). |

## Cognitive and learning

| File | What it covers |
|---|---|
| [`reasoning-router.md`](reasoning-router.md) | Mixture-of-experts routing, ASP domain governance, hybrid LLM/SLM/ASP planning. |
| [`learning.md`](learning.md) | Logging formats, dataset builders, model registry, rollout controls. |
| [`research/joint-shield-violations.md`](research/joint-shield-violations.md) | Why the two-robot joint shield allowed per-robot violations (issue #32): cause, evidence, fix. |

## Testing and benchmarking

| File | What it covers |
|---|---|
| [`testing.md`](testing.md) | 99-test ROS 2 compatibility suite (lifecycle, action, service, parameter, TF2, QoS, rosbag). |
| [`benchmarking.md`](benchmarking.md) | Methodology for reproducible performance, stability, and DX comparisons vs stock ROS 2. |

## Operations

| File | What it covers |
|---|---|
| [`ros2-integration.md`](ros2-integration.md) | rclrs migration status; end-to-end Nav2 + Gazebo TurtleBot 4 demo recipe. |
| [`errors.md`](errors.md) | Error codes catalog, propagation strategies, recovery patterns. |
| [`security.md`](security.md) | Identity (SROS2), key management, policy distribution, runtime hardening. |

## Suggested reading order

1. [`getting-started.md`](getting-started.md) — install, build, run a smoke test.
2. [`architecture.md`](architecture.md) — internalize the component model.
3. The README for whichever crate matches your goal:
   - building a planner → [`rus-neuroplan`](../crates/rus-neuroplan/README.md)
   - building a safe RL policy → [`rus-rl`](../crates/rus-rl/README.md)
   - integrating an existing ROS 2 stack → [`rus-ros2`](../crates/rus-ros2/README.md)
4. The deep-dive doc for the subsystem you're extending.
