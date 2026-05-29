# rus-health — watchdogs, deadlines, and component health for rus

[![Crates.io](https://img.shields.io/crates/v/rus-health.svg)](https://crates.io/crates/rus-health)
[![Docs.rs](https://docs.rs/rus-health/badge.svg)](https://docs.rs/rus-health)
[![CI](https://github.com/Skelf-Research/rus/actions/workflows/ci.yml/badge.svg)](https://github.com/Skelf-Research/rus/actions/workflows/ci.yml)
[![MSRV](https://img.shields.io/badge/MSRV-1.75-orange.svg)](https://github.com/Skelf-Research/rus#minimum-supported-rust-version)
[![License](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue.svg)](#license)

> **rus-health** is the watchdog and deadline-tracking layer of the
> `rus` runtime. Component heartbeats, missed-deadline counters, and
> failure-recovery policy live here.

## Features

- `HealthMonitor` aggregating per-component liveness.
- `DeadlineTracker` integrated with [`rus-executor`](../rus-executor/README.md).
- `Watchdog` that triggers recovery actions (restart, escalate, log)
  when components miss deadlines or stop heartbeating.
- TOML-configured policies via [`rus-config`](../rus-config/README.md).

## Quickstart

```toml
[dependencies]
rus-health = "0.1"
```

```rust
use rus_health::{DeadlineTracker, HealthMonitor};
use std::time::Duration;

#[tokio::main]
async fn main() {
    let monitor = HealthMonitor::new();
    let tracker = DeadlineTracker::new("control-loop", Duration::from_millis(20));
    let _guard = tracker.enter();
    // ... your control-loop iteration ...
    monitor.heartbeat("control-loop").await;
}
```

## Related crates

- [`rus-core`](../rus-core/README.md), [`rus-config`](../rus-config/README.md),
  [`rus-executor`](../rus-executor/README.md), [`rus-runtime`](../rus-runtime/README.md).

## License

Licensed under either of [MIT](../../LICENSE-MIT) or
[Apache 2.0](../../LICENSE-APACHE), at your option.
