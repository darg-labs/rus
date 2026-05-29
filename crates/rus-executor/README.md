# rus-executor — priority-aware multi-pool executor with deadline tracking

[![Crates.io](https://img.shields.io/crates/v/rus-executor.svg)](https://crates.io/crates/rus-executor)
[![Docs.rs](https://docs.rs/rus-executor/badge.svg)](https://docs.rs/rus-executor)
[![CI](https://github.com/Skelf-Research/rus/actions/workflows/ci.yml/badge.svg)](https://github.com/Skelf-Research/rus/actions/workflows/ci.yml)
[![MSRV](https://img.shields.io/badge/MSRV-1.75-orange.svg)](https://github.com/Skelf-Research/rus#minimum-supported-rust-version)
[![License](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue.svg)](#license)

> **rus-executor** runs the `rus` robotics runtime on five dedicated pools
> (`Control` FIFO, `Perception`, `Cognitive`, `Learning`, `RosBridge`)
> with per-pool priority scheduling, deadline tracking, and resource
> quotas. Control-loop tasks never get starved by long-running cognitive
> work.

## Features

- Five named pools matching `rus_core::ExecutorAffinity` variants.
- FIFO priority for the control pool (via `libc` `sched_setscheduler`
  hooks on Linux).
- Per-task `DeadlineTracker` that flags missed deadlines for
  [`rus-health`](../rus-health/README.md).
- Bounded queues with explicit backpressure.
- Resource quotas configured via [`rus-config`](../rus-config/README.md).

## Quickstart

```toml
[dependencies]
rus-executor = "0.1"
```

`robot.toml`:

```toml
[executor.pools.control]
threads = 2
priority = "fifo"

[executor.pools.cognitive]
threads = 4
priority = "normal"
```

## Related crates

- [`rus-core`](../rus-core/README.md) — `ExecutorAffinity` enum.
- [`rus-config`](../rus-config/README.md) — manifest schema.
- [`rus-health`](../rus-health/README.md) — deadline observer.
- [`rus-runtime`](../rus-runtime/README.md) — assembles the pools at boot.

## License

Licensed under either of [MIT](../../LICENSE-MIT) or
[Apache 2.0](../../LICENSE-APACHE), at your option.
