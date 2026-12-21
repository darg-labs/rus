# rus-compat-tests — ROS 2 compatibility test fixtures (internal)

[![Crates.io](https://img.shields.io/crates/v/rus-compat-tests.svg)](https://crates.io/crates/rus-compat-tests)
[![Docs.rs](https://docs.rs/rus-compat-tests/badge.svg)](https://docs.rs/rus-compat-tests)
[![CI](https://github.com/darg-labs/rus/actions/workflows/ci.yml/badge.svg)](https://github.com/darg-labs/rus/actions/workflows/ci.yml)
[![MSRV](https://img.shields.io/badge/MSRV-1.89-orange.svg)](https://github.com/darg-labs/rus#minimum-supported-rust-version)
[![License](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue.svg)](#license)

> **rus-compat-tests** is the internal test suite for the
> [`rus-ros2`](../rus-ros2/README.md) bridge: 99 unit tests of its
> lifecycle state machine, action servers, services, parameters, TF2 and
> QoS handling, written against the ROS 2 semantics. They run on the
> `stub` backend in CI. They do not start a ROS 2 graph or compare against
> reference ROS 2 nodes, and there are no rosbag tests.

> **Scope.** This crate is the test harness, not a library to depend on
> from outside the workspace. We publish it for transparency and so
> that downstream forks can reuse the fixtures, but the API has no
> stability guarantee.

## Running the suite

```bash
source /opt/ros/jazzy/setup.bash
cargo test -p rus-compat-tests --release
```

The same command runs without ROS 2 installed: the tests use the
`stub` backend, which is what CI runs. The test plan is in
[`docs/testing.md`](../../docs/testing.md). Interoperability with real
ROS 2 nodes has only been exercised by the Nav2 demo in
[`docs/ros2-integration.md`](../../docs/ros2-integration.md), on one
development machine.

## Related crates

- [`rus-ros2`](../rus-ros2/README.md), [`rus-runtime`](../rus-runtime/README.md).

## License

Licensed under either of [MIT](../../LICENSE-MIT) or
[Apache 2.0](../../LICENSE-APACHE), at your option.
