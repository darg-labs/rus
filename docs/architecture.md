# Architecture Overview

This runtime is organized as a single Rust executable that owns two buses:

1. **Internal bus** – strongly typed, zero-copy channels connecting components that run inside the process.
2. **ROS 2 bus** – the standard DDS-based graph that exposes selected internal entities for interoperability.

The sections below describe how components interact, how ROS compatibility is preserved (including lifecycle and action semantics), and how the system is deployed.

## Internal component model

- Every functional unit implements the `Component` trait and is registered through a manifest-driven macro/DSL.
- Components exchange data via typed topics (`Topic<T>`). Each topic declares its QoS, frequency bounds, and whether it is exportable to ROS.
- Executors schedule callbacks with explicit priorities so high-frequency loops (control, perception) are isolated from slower cognitive workloads.
- Health monitors watch each component, track deadlines, and can trigger automatic restart or safe-state transitions if callbacks misbehave.

## ROS 2 compatibility surface

The compatibility module (`rus-ros2` crate) is responsible for mirroring internal state into real ROS entities so tools see a first-class participant on the graph.

### Architecture

```
┌─────────────────────────────────────────────────────────┐
│                    RUS Runtime                          │
│  ┌─────────────┐  ┌─────────────┐  ┌─────────────┐     │
│  │ Components  │  │   Topics    │  │   Skills    │     │
│  └──────┬──────┘  └──────┬──────┘  └──────┬──────┘     │
│         │                │                │            │
│  ┌──────┴────────────────┴────────────────┴──────┐     │
│  │              ROS 2 Bridge (rus-ros2)          │     │
│  │  ┌──────────┐ ┌──────────┐ ┌──────────┐       │     │
│  │  │Lifecycle │ │  Topic   │ │  Action  │       │     │
│  │  │  Node    │ │  Bridge  │ │  Server  │       │     │
│  │  └──────────┘ └──────────┘ └──────────┘       │     │
│  └───────────────────────┬───────────────────────┘     │
└──────────────────────────┼─────────────────────────────┘
                           │
                   ┌───────┴───────┐
                   │   ROS 2 / DDS │
                   └───────────────┘
```

### Lifecycle nodes

- The `LifecycleNode` struct implements the full ROS 2 managed lifecycle state machine.
- States: `Unconfigured` → `Inactive` → `Active` → `Finalized`
- Transitions: `configure`, `activate`, `deactivate`, `cleanup`, `shutdown`
- Each lifecycle state transition is mapped to hooks on internal components so nav2/MoveIt flows can manage the runtime the same way they manage any other managed node.
- Transition failures propagate ROS-standard return codes and diagnostics.

### Topic bridging

- The `TopicBridge` system connects internal topics to ROS 2 with:
  - **Direction control**: Internal→ROS, ROS→Internal, or Bidirectional
  - **Rate limiting**: Prevent flooding DDS with high-frequency internal data
  - **QoS mapping**: Internal QoS translated to DDS QoS profiles
  - **Statistics tracking**: Messages bridged, dropped, errors

### Actions and services

- Internal skills that represent long-running work automatically register as ROS actions (goal, feedback, result topics) in addition to the internal promise/stream interface.
- Cancellation requests flow from ROS action clients into the plan executor, which emits `CancelToken`s back to the originating component.
- Services are backed by synchronous or asynchronous internal RPC traits; responses follow ROS QoS policies.

### Topics and parameters

- For each exposed topic, the compatibility layer owns the publisher/subscriber handles and handles serialization using generated message bindings.
- Parameters live in a typed internal store but are mirrored to ROS so `ros2 param` works; updates go through validation hooks before applying.

### Backend modes

The `rus-ros2` crate supports multiple backends:
- **Stub mode** (default): Development without ROS 2 installed - logs operations but doesn't communicate
- **rclrs mode** (planned): Full ROS 2 integration via ros2-rust bindings

## Topic exposure patterns

1. **Internal-only** – high-rate telemetry or control signals remain inside the runtime.
2. **Bridged** – topics that need ROS visibility define conversion logic and QoS profiles; the bridge enforces rate limits to avoid flooding DDS.
3. **Facade** – aggregated views (e.g., downsampled sensor data) are exposed separately from the internal firehose.

## Deployment topology

- **Drop-in brain**: a single ROS 2 node (`/robot_runtime`) that subscribes to sensors, publishes commands, and exposes services/actions. All other nodes (nav2, drivers) run unchanged.
- **Consolidated stack**: perception/control components move inside the runtime, while only select tools remain external.
- **Edge gateway**: the runtime is the only ROS process on a robot; all third-party stacks connect remotely via DDS/bridge.

## Configuration and manifests

- `robot.toml` (or equivalent) declares components, topic mappings, QoS profiles, lifecycle hooks, and ROS exposure settings.
- Build scripts validate manifests against message IDs and schemas at compile time to prevent mismatches.

This architecture allows teams to keep the ROS interface surface stable while optimizing everything behind it.

## Cognitive layer

The cognitive layer provides high-level reasoning and learning capabilities:

```
┌─────────────────────────────────────────────────────────────┐
│                     Cognitive Layer                          │
│  ┌─────────────┐  ┌─────────────┐  ┌─────────────┐          │
│  │rus-reasoning│  │   rus-asp   │  │rus-learning │          │
│  │   Router    │  │   Solver    │  │   Logger    │          │
│  └──────┬──────┘  └──────┬──────┘  └──────┬──────┘          │
│         │                │                │                  │
│  ┌──────┴────────────────┴────────────────┴──────┐          │
│  │              rus-skills (Plan Executor)       │          │
│  └───────────────────────┬───────────────────────┘          │
└──────────────────────────┼───────────────────────────────────┘
                           │
                   ┌───────┴───────┐
                   │  Components   │
                   └───────────────┘
```

### Crate responsibilities

| Crate | Role |
|-------|------|
| `rus-skills` | Skill trait, plan execution, preconditions/postconditions |
| `rus-reasoning` | Multi-backend LLM/SLM routing with failover |
| `rus-asp` | Answer Set Programming for constraint-satisfying plans |
| `rus-learning` | Experience capture, episode storage, model registry |
| `rus-security` | Authorization, audit logging, secret management |

### Data flow

1. Natural language goals arrive via ROS service or internal API
2. Reasoning router selects backend (LLM, SLM, or Hybrid LLM+ASP)
3. ASP solver generates constraint-satisfying plans when needed
4. Plan executor invokes skills with pre/postcondition checking
5. Experience logger captures all events for continuous learning
6. Model registry manages versioned models with shadow mode testing

## Compatibility testing

ROS 2 compatibility is a design goal. What is tested today:

- **In CI:** [`rus-compat-tests`](../crates/rus-compat-tests/README.md), 99
  unit tests on the `stub` backend of `rus-ros2` (no ROS 2 installation, no
  DDS graph). They check the bridge's lifecycle, action, service, parameter,
  TF2 and QoS logic against ROS 2 semantics as written in the tests.
- **By hand, on one development machine (ROS 2 Jazzy):** the Nav2 +
  Gazebo TurtleBot 4 demo in [`ros2-integration.md`](ros2-integration.md).

Not tested yet: discovery by stock tools against a live graph, rosbag
record/playback, rviz/rqt, and comparison with reference ROS 2 nodes. The
target test plan covers:

- Graph discovery (nodes, topics, services, actions visible via standard tools)
- Lifecycle transitions (all states and transitions work with `ros2 lifecycle`)
- Action semantics (goal, feedback, result, cancellation behave identically to native ROS 2)
- Service semantics (synchronous and asynchronous calls work correctly)
- Parameter API (get, set, list, describe all work via `ros2 param`)
- TF2 integration (transforms broadcast and lookup correctly)
- Rosbag compatibility (record and playback work unchanged)
- Tooling compatibility (rviz, rqt, and CLI tools work without modification)

See [`docs/testing.md`](testing.md) for the test plan.
