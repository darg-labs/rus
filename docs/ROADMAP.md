# Roadmap

> The open work, as issues grouped into Now / Next / Later, is in the
> top-level [`ROADMAP.md`](../ROADMAP.md) and on the
> [Darg Labs roadmap board](https://github.com/orgs/darg-labs/projects/1).
> This page is the phase-by-phase architecture plan and its status.

This document outlines the implementation roadmap for the rus runtime. Each phase builds on the previous, with clear milestones and deliverables.

## Status Legend

- :white_large_square: Not started
- :construction: In progress
- :white_check_mark: Complete

---

## Phase 1: Core Infrastructure

**Goal**: Establish the foundational runtime with internal messaging and component model.

| Task | Status | Description |
|------|--------|-------------|
| Internal message bus | :white_check_mark: | Zero-copy channels with typed topics (`rus-bus`) |
| `Component` trait | :white_check_mark: | Core trait definition and lifecycle hooks (`rus-core`) |
| Manifest DSL | :white_check_mark: | `robot.toml` parsing and validation (`rus-config`) |
| Executor pools | :white_check_mark: | Control, perception, cognitive, learning, ROS bridge executors (`rus-executor`) |
| Priority scheduling | :white_check_mark: | Thread priority setting (SCHED_FIFO on Linux with CAP_SYS_NICE) |
| Health monitor | :white_check_mark: | Deadline tracking and watchdog timers (`rus-health`) |
| Structured logging | :white_check_mark: | Tracing with secret redaction (`rus-logging`) |
| Runtime wiring | :white_check_mark: | Main binary with signal handling (`rus-runtime`) |
| Component manager | :white_check_mark: | Lifecycle state machine and component registration |

**Milestone**: Runtime starts, loads components from manifest, executes callbacks with priority scheduling. :white_check_mark:

---

## Phase 2: ROS 2 Compatibility Surface

**Goal**: Present a valid ROS 2 interface that passes all compatibility tests.

| Task | Status | Description |
|------|--------|-------------|
| ROS 2 bridge crate | :white_check_mark: | `rus-ros2` crate with DDS/rclrs integration |
| Lifecycle node | :white_check_mark: | Managed node with all state transitions |
| Topic bridging | :white_check_mark: | Internal topics exposed to ROS with rate limiting |
| Service mapping | :white_check_mark: | Internal RPC exposed as ROS services |
| Action server | :white_check_mark: | Skills exposed as ROS actions |
| Parameter server | :white_check_mark: | Parameters mirrored to ROS with validation |
| TF2 integration | :white_check_mark: | Transform broadcasting and lookup |
| QoS translation | :white_check_mark: | Internal QoS mapped to DDS QoS |
| Runtime integration | :white_check_mark: | ROS 2 bridge integrated into runtime |
| **Compatibility tests** | :white_check_mark: | Full test suite with 99 tests (lifecycle, action, service, parameter, TF2, QoS) |

**Milestone**: All compatibility tests pass. Runtime works with `ros2` CLI, rviz, rosbag, and rqt tools. :white_check_mark:

---

## Phase 3: Skills & Plan Execution

**Goal**: Implement the cognitive layer foundation for task execution.

| Task | Status | Description |
|------|--------|-------------|
| `Skill` trait | :white_check_mark: | Core skill abstraction with schema |
| `SkillSchema` | :white_check_mark: | JSON Schema generation for inputs/outputs |
| `SafetyLevel` enum | :white_check_mark: | ReadOnly, LowRisk, HighRisk, Critical |
| `SkillHandle` | :white_check_mark: | Status streams, result futures, cancellation |
| `SkillManager` | :white_check_mark: | Skill registry and invocation |
| Plan schema | :white_check_mark: | Versioned plan document structure |
| Plan validator | :white_check_mark: | Schema and skill reference validation |
| Plan executor | :white_check_mark: | Sequential execution with pre/postconditions |
| Skill ↔ Action bridge | :white_check_mark: | Map skills to ROS actions bidirectionally |
| Built-in skills | :white_check_mark: | `echo`, `wait`, `log` for testing |

**Milestone**: Skills can be invoked via ROS actions. Plans execute with precondition checking. :white_check_mark:

---

## Phase 4: Security Foundation

**Goal**: Implement security mechanisms required for production deployment.

| Task | Status | Description |
|------|--------|-------------|
| SROS2 integration | :white_large_square: | Load governance and permissions files |
| DDS security context | :white_large_square: | Initialize secure DDS participants |
| Key provisioning | :white_large_square: | Encrypted keystore with secure bootstrap |
| Certificate rotation | :white_large_square: | In-place credential refresh |
| Secret management | :white_large_square: | Pinned memory, zeroization, capability access |
| Audit logging | :white_large_square: | Signed logs for lifecycle and skill events |
| Dual authorization | :white_large_square: | Approval flow for Critical skills |

**Milestone**: Runtime passes security audit. SROS2 enabled deployments work correctly.

---

## Phase 5: Reasoning Router

**Goal**: Implement the multi-backend reasoning system.

| Task | Status | Description |
|------|--------|-------------|
| `ReasoningRequest` | :white_check_mark: | Request structure with context and hints |
| `ReasoningResponse` | :white_check_mark: | Response with metrics and backend info |
| Router interface | :white_check_mark: | Backend selection logic |
| Rule-based routing | :white_check_mark: | Initial routing rules (Chat → SLM, Plan → Hybrid) |
| SLM backend | :white_large_square: | Local model integration (Ollama, vLLM) |
| LLM backend | :white_check_mark: | Remote API integration (Anthropic, OpenAI) |
| Backend failover | :white_check_mark: | Timeout handling and escalation |
| Circuit breakers | :white_large_square: | Prevent cascade failures |
| Telemetry collection | :white_large_square: | Latency, success rate, overrides |

**Milestone**: Natural language requests route to appropriate backend. Failover works correctly. :white_check_mark:

---

## Phase 6: ASP Integration

**Goal**: Add constraint-satisfying planning via Answer Set Programming.

| Task | Status | Description |
|------|--------|-------------|
| `PlanningProblem` struct | :white_check_mark: | Structured problem representation |
| Problem synthesis | :white_check_mark: | LLM/SLM converts NL to PlanningProblem |
| ASP encoding | :white_check_mark: | Generate Clingo programs from problems |
| Clingo integration | :white_check_mark: | Solver invocation with timeout |
| Answer set parsing | :white_check_mark: | Extract plans from solver output |
| Plan translation | :white_check_mark: | Convert answer sets to canonical plans |
| Domain model loading | :white_check_mark: | Versioned domain rules from files |
| Domain hot reload | :white_check_mark: | Staged validation and atomic promotion |
| UNSAT handling | :white_check_mark: | Constraint relaxation and fallback |
| Hybrid mode | :white_check_mark: | LLM + ASP combined pipeline |

**Milestone**: Complex multi-constraint planning works. Domain models can be updated without restart. :white_check_mark:

---

## Phase 7: Continuous Learning

**Goal**: Implement experience capture and model improvement pipeline.

| Task | Status | Description |
|------|--------|-------------|
| `ExperienceLogger` | :white_check_mark: | Event capture component (`rus-learning`) |
| `learning.events` channel | :white_check_mark: | Bounded buffer with backpressure |
| Episode schema | :white_check_mark: | Structured episode records with metadata |
| Skill invocation logging | :white_check_mark: | Capture all skill executions |
| Plan execution logging | :white_check_mark: | Capture plan outcomes |
| On-robot storage | :white_check_mark: | Rolling window with compression (gzip) |
| Fleet backend streaming | :white_check_mark: | Pseudonymized data export |
| Model artifact registry | :white_check_mark: | Version, checksum, compatibility metadata |
| Shadow mode | :white_check_mark: | Run new models without affecting behavior |
| Model promotion | :white_check_mark: | Staged rollout with activation |
| Resource quotas | :white_large_square: | CPU/memory limits for learning executor |

**Milestone**: Episodes are captured and stored. New models can be deployed via shadow mode. :white_check_mark:

---

## Phase 8: Tooling & Developer Experience

**Goal**: Build tools that make development and debugging easy.

| Task | Status | Description |
|------|--------|-------------|
| `rus-runtime` CLI | :white_large_square: | Main binary with config and logging flags |
| `planctl` CLI | :white_large_square: | Plan validation and inspection |
| `skillgen` CLI | :white_large_square: | Generate LLM tool definitions from skills |
| `rusctl` CLI | :white_large_square: | Runtime inspection and control |
| Config validation | :white_large_square: | Detailed error messages for invalid config |
| Diagnostic topics | :white_large_square: | Executor stats, health, errors |
| Debug endpoints | :white_large_square: | Error history, component state services |
| `tokio-console` support | :white_large_square: | Async debugging |
| Example skills | :white_large_square: | `navigate_to`, `pick`, `drop` examples |
| Example configs | :white_large_square: | Sample `robot.toml` for common scenarios |

**Milestone**: Developer can go from zero to running skill in under 30 minutes.

---

## Phase 9: Validation & Benchmarking

**Goal**: Prove compatibility and performance claims with reproducible evidence.

| Task | Status | Description |
|------|--------|-------------|
| Benchmark harness | :white_large_square: | Automated benchmark execution |
| Latency instrumentation | :white_large_square: | Sensor → control loop probes |
| Throughput tests | :white_large_square: | Max sustainable message rates |
| CPU/memory profiling | :white_large_square: | Per-executor resource usage |
| 48h stability test | :white_large_square: | Long-duration synthetic workload |
| Nav2 integration test | :white_large_square: | Full navigation stack validation |
| MoveIt integration test | :white_large_square: | Manipulation stack validation |
| "Hero demo" | :white_large_square: | Site-aware task planner showcase |
| Results documentation | :white_large_square: | Plots, tables in `benchmarks/` |
| Comparison report | :white_large_square: | Runtime vs stock ROS 2 analysis |

**Milestone**: Published benchmarks show compatibility and performance improvements.

---

## Phase Summary

| Phase | Name | Status | Key Deliverable |
|-------|------|--------|-----------------|
| 1 | Core Infrastructure | :white_check_mark: | Runtime with component execution |
| 2 | ROS 2 Compatibility | :white_check_mark: | All compatibility tests pass |
| 3 | Skills & Plans | :white_check_mark: | Task execution via ROS actions |
| 4 | Security | :white_large_square: | Production-ready security |
| 5 | Reasoning Router | :white_check_mark: | Multi-backend reasoning |
| 6 | ASP Integration | :white_check_mark: | Constraint-satisfying planning |
| 7 | Continuous Learning | :white_check_mark: | Experience capture and model deployment |
| 8 | Tooling | :white_large_square: | Developer tools and examples |
| 9 | Validation | :construction: | `rus-bench` harness + uniform 5-model × 11-task matrix collected (see [research program](#research-program) below) |
| 10 | Neurosymbolic Planning (GROUND) | :white_check_mark: | `rus-neuroplan`: domain-checked grounding + unsat-core repair; runs live; Paper 1 drafted |
| 11 | Shielded RL | :white_check_mark: | `rus-rl`: ASP-synthesized real-time shield; 0 hard-constraint violations during training |
| 12 | Determinism & Certificates | :white_check_mark: | `CachingProvider` (record/replay) + self-verifying plan certificates; bit-exact RL replay |
| 13 | ROS 2 Integration | :construction: | Jazzy + Nav2 installed and `r2r` builds; full Nav2 bidirectional demo pending [rclrs migration](ros2-integration.md) |

---

## Dependencies

```
Phase 1 ──→ Phase 2 ──→ Phase 3 ──→ Phase 5 ──→ Phase 6
                │                      │
                ↓                      ↓
            Phase 4              Phase 7
                                       │
                                       ↓
                            Phase 8 ──→ Phase 9
```

- **Phase 2** requires Phase 1 (need internal bus before bridging to ROS)
- **Phase 3** requires Phase 2 (skills exposed via ROS actions)
- **Phase 4** can proceed in parallel after Phase 2
- **Phase 5** requires Phase 3 (reasoning produces plans)
- **Phase 6** requires Phase 5 (ASP is a reasoning backend)
- **Phase 7** requires Phase 5 (learning from reasoning outcomes)
- **Phase 8** can proceed incrementally throughout
- **Phase 9** requires all other phases
- **Phase 10–12** (research program) build on Phases 3, 5, 6 (skills, reasoning, ASP)
- **Phase 13** (real ROS 2 via rclrs) extends Phase 2's compat surface

---

## Research Program

Phases 10–12 form a publishable research program on top of the runtime. Code in
this repo. The figure and table scripts in `benchmarks/analysis/` write to
`figures/` (override with `--out-dir` or `RUS_FIGURES_DIR`); the manuscripts
themselves are not public yet.

**Paper 1 — Grounded Neurosymbolic Task Planning (GROUND).** Closed-loop LLM↔ASP
planning with domain-checked grounding and unsat-core-guided repair, anytime
under deadlines, certificate-carrying. Implemented in `rus-neuroplan`; evaluated
against a 2025 LLM-as-formalizer SOTA baseline by `rus-bench` across blocksworld
and a multi-robot warehouse with five open-weight models (gemma3:4b/12b/27b,
gpt-oss:20b/120b). The paper reports that solver grounding raises plan
validity most on weaker models while strong models saturate, and that GROUND
beats generic re-prompting when the first synthesis is close but wrong (paper
result; the run file is not public, so no figures are quoted here; see
[`CLAIMS.md`](../CLAIMS.md)).

**Paper 2 — Shielded RL with Answer-Set Constraints.** The same ASP world model
is reused as a runtime shield over an RL policy. Implemented in `rus-rl`:
deterministic gridworld + tabular Q-learner + ASP-synthesized real-time shield.
Demonstration: unshielded tabular Q-learning incurs 98 hard-constraint
violations during training on a 6×6 hazard grid; the ASP-shielded learner incurs
**zero**, and the run replays exactly
([receipt](../receipts/shield/shield_demo-2026-12-17.log)). The neural-network
demos replay bit for bit for a fixed seed too
([`receipts/rl/`](../receipts/rl/summary.md), `crates/rus-rl/tests/determinism.rs`).

**Determinism & certificates** (Phase 12) underpin both papers: a record/replay
`CachingProvider` makes LLM-driven runs reproducible; plan certificates are
self-contained and re-verifiable by a third party.

---

## Contributing

See [CONTRIBUTING.md](../CONTRIBUTING.md) for how to contribute to any phase.

To work on a specific phase:
1. Check the phase status above
2. Pick an unclaimed task
3. Open an issue to discuss approach
4. Submit PR with tests

---

## Updates

This roadmap is a living document. Updates are made as:
- Tasks are completed (status changes)
- New requirements emerge (tasks added)
- Priorities shift (phases reordered)

Last updated: 2026-05-28 (research program: Phases 10–13 added)
