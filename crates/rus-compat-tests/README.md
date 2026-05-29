# rus-compat-tests — ROS 2 compatibility test fixtures (internal)

[![Crates.io](https://img.shields.io/crates/v/rus-compat-tests.svg)](https://crates.io/crates/rus-compat-tests)
[![Docs.rs](https://docs.rs/rus-compat-tests/badge.svg)](https://docs.rs/rus-compat-tests)
[![CI](https://github.com/Skelf-Research/rus/actions/workflows/ci.yml/badge.svg)](https://github.com/Skelf-Research/rus/actions/workflows/ci.yml)
[![MSRV](https://img.shields.io/badge/MSRV-1.75-orange.svg)](https://github.com/Skelf-Research/rus#minimum-supported-rust-version)
[![License](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue.svg)](#license)

> **rus-compat-tests** is the internal test suite that verifies the
> [`rus-ros2`](../rus-ros2/README.md) bridge stays behaviourally
> identical to a stock ROS 2 node: lifecycle transitions, action
> servers/clients, services, parameters, TF2, QoS profiles, and rosbag.

> **Scope.** This crate is the test harness, not a library to depend on
> from outside the workspace. We publish it for transparency and so
> that downstream forks can reuse the fixtures, but the API has no
> stability guarantee.

## Running the suite

```bash
source /opt/ros/jazzy/setup.bash
cargo test -p rus-compat-tests --release
```

The 99-test suite is documented in
[`docs/testing.md`](../../docs/testing.md); the harness compares
behaviour against `rclpy` reference nodes.

## Related crates

- [`rus-ros2`](../rus-ros2/README.md), [`rus-runtime`](../rus-runtime/README.md).

## License

Licensed under either of [MIT](../../LICENSE-MIT) or
[Apache 2.0](../../LICENSE-APACHE), at your option.
