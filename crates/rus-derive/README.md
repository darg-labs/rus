# rus-derive — procedural macros for the rus robotics runtime

[![Crates.io](https://img.shields.io/crates/v/rus-derive.svg)](https://crates.io/crates/rus-derive)
[![Docs.rs](https://docs.rs/rus-derive/badge.svg)](https://docs.rs/rus-derive)
[![CI](https://github.com/Skelf-Research/rus/actions/workflows/ci.yml/badge.svg)](https://github.com/Skelf-Research/rus/actions/workflows/ci.yml)
[![MSRV](https://img.shields.io/badge/MSRV-1.75-orange.svg)](https://github.com/Skelf-Research/rus#minimum-supported-rust-version)
[![License](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue.svg)](#license)

> **rus-derive** ships the proc-macros used by the `rus` workspace.
> Today that means `#[derive(Message)]`; over time, lifecycle and skill
> derives will follow the same pattern.

> **Scope.** This crate is `proc-macro = true`. It has no runtime API
> of its own; use [`rus-core`](../rus-core/README.md) for the trait
> definitions the macros implement.

## Quickstart

```toml
[dependencies]
rus-core = "0.1"
rus-derive = "0.1"
```

```rust
use rus_core::Message;
use rus_derive::Message;

#[derive(Debug, Clone, Message, serde::Serialize, serde::Deserialize)]
#[message(type_id = "demo/Ping/v1", ros_type = "std_msgs/UInt32")]
struct Ping(u32);
```

The optional `type_id` and `ros_type` attributes are read by
[`rus-bus`](../rus-bus/README.md) and [`rus-ros2`](../rus-ros2/README.md)
for topic-registry keys and ROS 2 bridging respectively.

## Related crates

- [`rus-core`](../rus-core/README.md) — `Message` trait.
- [`rus-bus`](../rus-bus/README.md), [`rus-ros2`](../rus-ros2/README.md) — consumers.

## License

Licensed under either of [MIT](../../LICENSE-MIT) or
[Apache 2.0](../../LICENSE-APACHE), at your option.
