# Benchmarking & Proof of Superiority

To demonstrate compatibility, performance, and DX improvements, benchmarks must be reproducible and fair. This document defines the methodology.

> **Note**: This document focuses on **performance benchmarking**. For the comprehensive **compatibility test suite** that validates ROS 2 interoperability, see [`docs/testing.md`](testing.md).

## Scenario

- Target system: multi-robot warehouse AMRs running nav2, standard drivers, and rviz tooling.
- Two configurations:
  1. **Baseline** – stock ROS 2 nodes communicating over DDS.
  2. **Runtime** – same algorithms, same ROS-facing topics, but perception/control/decision components run inside the Rust runtime.

## Compatibility validation

Compatibility is validated through the **automated compatibility test suite** defined in [`docs/testing.md`](testing.md). Key validations include:

- **Graph tests**: `ros2 node list`, `ros2 topic list`, `ros2 service list`, `ros2 action list` return expected results
- **Lifecycle tests**: All lifecycle transitions work correctly with standard tooling
- **Action/Service tests**: ROS action and service semantics are fully compatible
- **Tooling tests**: rosbag record/playback, rviz, rqt tools work unchanged
- **Integration tests**: Nav2 bringup, MoveIt planning work with runtime as drop-in replacement

All compatibility tests must pass before any benchmark comparison is valid. Differences in topic names, QoS, parameters, or TF trees must be documented and justified.

## Performance metrics

1. **Latency** – instrument sensor → perception → control loop with probes at identical points in both stacks. Record average, p95, p99.
2. **Throughput** – measure max sustainable sensor publish rate before message loss exceeds 0.1%.
3. **CPU & memory** – collect per-core utilization and RSS for each process/container.

Instrumentation scripts live in the repo and use the same dataset/maps to avoid hidden bias.

## Stability & reliability

- Long-duration run (≥48 h) with synthetic workloads.
- Track node crashes/restarts, DDS disconnects, deadline misses, and watchdog events.
- Provide failure logs for any incidents.

## Developer experience

- Time-to-first-task study: document the steps, commands, and minutes required for a fresh engineer to run “move pallet from A to B” on each stack.
- Count number of config files touched and artifacts built.
- Capture subjective surveys but focus on measurable data (steps, LOC, image size, etc.).

## Immediate impact hero demo

To complement raw benchmarks, stage a “site-aware task planner” showcase:

1. **Day 1** – robot boots with generic skills (`navigate_to`, `pick`, `drop`, `wait`) and default semantic mappings. Operators issue natural-language tasks such as “Move two empty pallets to staging B and keep one robot free for rush jobs.” LLM interprets the request, ASP enforces constraints, and the runtime executes the generated plan via nav2.
2. **Day N** – after logging several episodes and deploying updated models (per `docs/learning.md`), rerun the same tasks. Demonstrate fewer clarifying questions, better route choices, and adherence to local vocabulary (“John’s corner,” “the long dock”).

Publish before/after metrics (operator override rate, average completion time, congestion incidents) to show immediate value when dropping the runtime into an existing ROS deployment.

## Reporting

- Raw results plus plots (latency distributions, CPU usage, etc.) checked into `benchmarks/` so others can reproduce.
- Each chart includes commit hashes for both stacks and versions of nav2, drivers, and the runtime.

Adhering to this plan ensures that any superiority claims rest on transparent, repeatable evidence rather than anecdote.
