# Rust ROS-Compatible Runtime

A single Rust binary that speaks ROS 2 natively while running a safer, faster, and more opinionated robotics runtime internally. The goal is to keep every ROS 2 tool, driver, and third-party node working unchanged while unlocking modern DX, deterministic performance, and first-class cognitive/learning capabilities.

## Why this exists

Robotics teams routinely hit the same limits: DDS overhead on high-rate sensors, sprawling multi-package deployments, fragile launch graphs, and difficulty mixing modern AI capabilities with safety-critical control. This runtime reframes the problem:

- **ROS 2 on the outside** – lifecycle-compliant nodes, services, actions, tf, rosbag, and tooling all work exactly as expected.
- **Rust on the inside** – zero-copy internal bus, typed components, structured logging, and strict concurrency.
- **Cognitive & learning layers** – skills, planners, LLM/SLM/ASP routing, and continuous improvement are baked in rather than bolted on.

## High-level architecture

1. **Internal Component Graph** – Rust components exchange strongly typed messages over an in-process bus with real-time executors, health monitoring, and watchdogs.
2. **ROS 2 Compatibility Surface** – a dedicated module mirrors topics, services, parameters, actions, and lifecycle state so external nodes simply see another ROS participant.
3. **Cognitive Layer** – typed skills, tool-aware model orchestrator, plan executor, and a router that selects between LLMs, SLMs, and ASP based on the task.
4. **Learning Layer** – deterministic event logging, offline/online dataset builders, versioned model/artifact loading, and sandboxed evaluation paths.
5. **Safety & Security Envelope** – SROS2 identities, secret rotation, audit logging, and configurable guardrails on every skill invocation.

The internal and external buses are bridged selectively: performance-critical loops stay internal, while required interoperability points are exported with ROS semantics.

## Document map

All detailed guidance lives under `docs/`:

- `docs/architecture.md` – component model, ROS lifecycle/action support, topic bridging, and deployment topology.
- `docs/security.md` – identity, key management, policy distribution, and runtime hardening requirements.
- `docs/skills-and-plans.md` – canonical schemas for skills, plans, feedback, and cancellation semantics shared by LLM, ASP, and executors.
- `docs/learning.md` – logging formats, resource isolation, dataset building, and rollout controls for continuously learned models.
- `docs/reasoning-router.md` – mixture-of-experts routing rules, ASP domain governance, and hybrid planning flows.
- `docs/benchmarking.md` – reproducible methodology for compatibility, performance, stability, and DX comparisons against stock ROS 2 stacks.

Start with `docs/architecture.md` if you need the mental model, and branch into the other documents for deeper concerns like safety, reasoning, or validation.
