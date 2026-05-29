# rus-runtime — the rus binary: ROS 2-compatible Rust robotics runtime

[![Crates.io](https://img.shields.io/crates/v/rus-runtime.svg)](https://crates.io/crates/rus-runtime)
[![Docs.rs](https://docs.rs/rus-runtime/badge.svg)](https://docs.rs/rus-runtime)
[![CI](https://github.com/Skelf-Research/rus/actions/workflows/ci.yml/badge.svg)](https://github.com/Skelf-Research/rus/actions/workflows/ci.yml)
[![MSRV](https://img.shields.io/badge/MSRV-1.75-orange.svg)](https://github.com/Skelf-Research/rus#minimum-supported-rust-version)
[![License](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue.svg)](#license)

> **rus-runtime** is the single `rus` binary that orchestrates the full
> Rust robotics runtime: zero-copy internal bus, multi-priority executors,
> health watchdogs, ROS 2 compatibility surface, skill system, and the
> cognitive/learning layers — all started from one `robot.toml` manifest.

## Quickstart

```toml
[dependencies]
rus-runtime = "0.1"
```

Run a node from a manifest:

```bash
rus-runtime --config ./robot.toml
```

A minimal `robot.toml`:

```toml
[runtime]
name = "demo"

[executor.pools.control]
threads = 2
priority = "fifo"

[ros2]
namespace = "/demo"
```

## What it wires up

- [`rus-core`](../rus-core/README.md) — component / message / context model.
- [`rus-bus`](../rus-bus/README.md) — internal zero-copy bus.
- [`rus-executor`](../rus-executor/README.md) — multi-priority pools.
- [`rus-config`](../rus-config/README.md) — `robot.toml` parser.
- [`rus-health`](../rus-health/README.md) — watchdogs + deadlines.
- [`rus-logging`](../rus-logging/README.md) — structured logs.
- [`rus-ros2`](../rus-ros2/README.md) — ROS 2 compatibility layer.

## Related crates

- [`rus-skills`](../rus-skills/README.md) for the cognitive layer.
- [`rus-rl`](../rus-rl/README.md) for safe-RL policies under the same runtime.
- See [`docs/getting-started.md`](../../docs/getting-started.md).

## License

Licensed under either of [MIT](../../LICENSE-MIT) or
[Apache 2.0](../../LICENSE-APACHE), at your option.
