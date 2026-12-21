# Executor Model

The runtime uses a multi-executor architecture to isolate workloads by priority and to detect deadline misses in critical control loops. It runs on a general-purpose OS and makes no hard real-time guarantee. This document explains the executor hierarchy, scheduling semantics, and deadline monitoring.

## Executor hierarchy

The runtime maintains four executor pools, each with distinct priority levels and resource allocations:

```
┌─────────────────────────────────────────────────────────────┐
│                     Runtime Process                          │
├─────────────────────────────────────────────────────────────┤
│  ┌──────────────┐  Priority: REALTIME (SCHED_FIFO)          │
│  │   Control    │  Threads: 2 (configurable)                │
│  │   Executor   │  Deadline: 1ms default                    │
│  │              │  Use: Motion control, safety monitors     │
│  └──────────────┘                                           │
├─────────────────────────────────────────────────────────────┤
│  ┌──────────────┐  Priority: HIGH (nice -10)                │
│  │  Perception  │  Threads: 4 (configurable)                │
│  │   Executor   │  Deadline: 10ms default                   │
│  │              │  Use: Sensor processing, SLAM, detection  │
│  └──────────────┘                                           │
├─────────────────────────────────────────────────────────────┤
│  ┌──────────────┐  Priority: NORMAL (nice 0)                │
│  │  Cognitive   │  Threads: 2 (configurable)                │
│  │   Executor   │  Deadline: none                           │
│  │              │  Use: Planning, reasoning, skill exec     │
│  └──────────────┘                                           │
├─────────────────────────────────────────────────────────────┤
│  ┌──────────────┐  Priority: LOW (nice 10)                  │
│  │  Learning    │  Threads: 1 (configurable)                │
│  │   Executor   │  Deadline: none                           │
│  │              │  Use: Event logging, feature extraction   │
│  └──────────────┘                                           │
├─────────────────────────────────────────────────────────────┤
│  ┌──────────────┐  Priority: LOW (nice 10)                  │
│  │  ROS Bridge  │  Threads: 2 (fixed)                       │
│  │   Executor   │  Deadline: none                           │
│  │              │  Use: DDS I/O, serialization              │
│  └──────────────┘                                           │
└─────────────────────────────────────────────────────────────┘
```

## Executor assignment

Components declare their executor affinity via the `Component` trait:

```rust
impl Component for MotionController {
    fn executor(&self) -> ExecutorAffinity {
        ExecutorAffinity::Control
    }

    fn deadline(&self) -> Option<Duration> {
        Some(Duration::from_micros(1000))
    }

    // ...
}
```

Available affinities:

| Affinity | Use Case |
|----------|----------|
| `Control` | Hard real-time loops (motion, safety) |
| `Perception` | Sensor processing, moderate latency tolerance |
| `Cognitive` | Planning, reasoning, non-time-critical work |
| `Learning` | Background analytics, logging |
| `RosBridge` | Reserved for ROS compatibility layer |

## Scheduling semantics

### Control executor

- Runs with real-time scheduling (`SCHED_FIFO`) when available
- Callbacks are non-preemptible within their time slice
- Deadline monitoring is strict; misses trigger health alerts
- Should only contain short, deterministic callbacks

### Perception executor

- Elevated priority but not real-time
- Supports async I/O for sensor drivers
- Deadline monitoring is advisory; misses are logged but tolerated

### Cognitive executor

- Standard priority for CPU-bound planning work
- No deadline enforcement
- Async-friendly for LLM/SLM API calls
- Backpressure from this executor does not affect control loops

### Learning executor

- Lowest priority; yields to all other work
- CPU and memory quotas enforced (configurable)
- Disk I/O is throttled to prevent interference
- Never blocks or delays higher-priority executors

### ROS Bridge executor

- Isolated pool for DDS operations
- Prevents DDS latency spikes from affecting internal bus
- Failure or slowdown contained to ROS compatibility layer

## Deadline monitoring

Components with deadlines are monitored by the health system:

```rust
// Deadline configuration
[executors]
enable_deadlines = true
control_deadline_us = 1000      # 1ms
perception_deadline_us = 10000  # 10ms
```

### Monitoring behavior

1. **Timer starts** when callback begins execution
2. **Timer stops** when callback completes
3. **Violation recorded** if duration exceeds deadline
4. **Consecutive misses tracked** per component

### Escalation policy

```rust
[health]
max_deadline_misses = 3
failure_action = "restart"  # restart | safe_state | shutdown
max_restart_attempts = 3
```

| Consecutive Misses | Action |
|-------------------|--------|
| 1 | Log warning, increment counter |
| 2 | Log error, emit diagnostic |
| 3 (threshold) | Trigger `failure_action` |
| After max restarts | Escalate to `safe_state` or `shutdown` |

## Resource quotas

The learning executor enforces resource limits to prevent runaway analytics:

```rust
[learning]
# CPU quota as percentage of one core
cpu_quota_percent = 50

# Memory limit in MB
memory_limit_mb = 256

# Disk write rate limit in MB/s
disk_write_rate_mb_s = 10
```

Exceeding quotas triggers throttling, not termination. The logger will drop least-recent episodes if disk budgets are exceeded.

## Thread affinity (optional)

For maximum determinism, pin executors to specific CPU cores:

```toml
[executors.affinity]
control_cores = [0, 1]
perception_cores = [2, 3, 4, 5]
cognitive_cores = [6, 7]
learning_cores = [8]
ros_bridge_cores = [9, 10]
```

This requires sufficient cores and may not be appropriate for all deployments.

## Async runtime integration

All executors are built on Tokio with custom scheduling hooks:

- Control executor uses a dedicated runtime with `enable_time` disabled to avoid timer thread interference
- Other executors share work-stealing pools with priority-aware task injection
- Channel sends from high-priority to low-priority executors are non-blocking
- Channel receives in high-priority executors use bounded buffers with backpressure

## Debugging executor issues

### View executor statistics

```bash
ros2 topic echo /my_robot/executor_stats
```

Output includes:
- Callback execution times (mean, p95, p99)
- Deadline violations per component
- Queue depths
- Thread utilization

### Enable verbose deadline logging

```bash
rus-runtime --config robot.toml --log-level trace
```

### Profile with tracing

The runtime supports `tokio-console` for async debugging:

```bash
RUSTFLAGS="--cfg tokio_unstable" cargo build --features console
tokio-console
```

## Best practices

1. **Keep control callbacks short**: Target <500us for control loops
2. **Avoid blocking I/O in control/perception**: Use async alternatives
3. **Don't share mutexes across executor boundaries**: Use channels instead
4. **Test deadline compliance under load**: Use the benchmarking suite
5. **Monitor in production**: Enable diagnostics publishing for fleet visibility
