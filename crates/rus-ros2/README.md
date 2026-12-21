# rus-ros2 — ROS 2 compatibility layer via rclrs

[![Crates.io](https://img.shields.io/crates/v/rus-ros2.svg)](https://crates.io/crates/rus-ros2)
[![Docs.rs](https://docs.rs/rus-ros2/badge.svg)](https://docs.rs/rus-ros2)
[![CI](https://github.com/darg-labs/rus/actions/workflows/ci.yml/badge.svg)](https://github.com/darg-labs/rus/actions/workflows/ci.yml)
[![MSRV](https://img.shields.io/badge/MSRV-1.89-orange.svg)](https://github.com/darg-labs/rus#minimum-supported-rust-version)
[![License](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue.svg)](#license)

> **rus-ros2** exposes a `rus` runtime as a normal ROS 2 participant.
> Lifecycle, actions, services, parameters, TF2 and QoS are implemented
> to ROS 2 semantics and unit-tested on the `stub` backend
> ([`rus-compat-tests`](../rus-compat-tests/README.md), 99 tests, no ROS 2
> graph); against real ROS 2 (Jazzy, `r2r`) only the Nav2 goal path has
> been run, on one development machine, not in CI. Internal pub/sub stays zero-copy
> on the [`rus-bus`](../rus-bus/README.md) side, and only the topics you
> mark for export are bridged.

## Features

- `Ros2Bridge` selectively maps internal `rus-bus` topics to ROS 2.
- `LifecycleNode` mirrors the standard ROS 2 lifecycle state machine.
- `ActionServer` + service hooks; the end-to-end Nav2 + TurtleBot 4
  Gazebo demo (run once on one development machine, not in CI) lives in
  [`docs/ros2-integration.md`](../../docs/ros2-integration.md).
- Two backends, both available via Cargo features:
  - `stub` (default) — compiles without ROS 2 installed; useful for
    builds that don't need the bridge.
  - `r2r` — real ROS 2 via the legacy `r2r` bindings. The migration to
    `ros2-rust`/`rclrs` is staged; see the integration doc for the
    colcon workspace setup.

## Quickstart

```toml
[dependencies]
rus-ros2 = { version = "0.1", features = ["stub"] }
```

To run the Nav2 demo (requires ROS 2 Jazzy sourced):

```bash
source /opt/ros/jazzy/setup.bash
export RMW_IMPLEMENTATION=rmw_cyclonedds_cpp
cargo build -p rus-ros2 --features ros2 --example nav2_goal
```

See [`docs/ros2-integration.md`](../../docs/ros2-integration.md) for the
full pipeline.

## Related crates

- [`rus-core`](../rus-core/README.md), [`rus-bus`](../rus-bus/README.md),
  [`rus-config`](../rus-config/README.md), [`rus-health`](../rus-health/README.md),
  [`rus-runtime`](../rus-runtime/README.md).

## License

Licensed under either of [MIT](../../LICENSE-MIT) or
[Apache 2.0](../../LICENSE-APACHE), at your option.
