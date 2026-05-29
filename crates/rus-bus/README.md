# rus-bus — zero-copy typed pub/sub message bus

[![Crates.io](https://img.shields.io/crates/v/rus-bus.svg)](https://crates.io/crates/rus-bus)
[![Docs.rs](https://docs.rs/rus-bus/badge.svg)](https://docs.rs/rus-bus)
[![CI](https://github.com/Skelf-Research/rus/actions/workflows/ci.yml/badge.svg)](https://github.com/Skelf-Research/rus/actions/workflows/ci.yml)
[![MSRV](https://img.shields.io/badge/MSRV-1.75-orange.svg)](https://github.com/Skelf-Research/rus#minimum-supported-rust-version)
[![License](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue.svg)](#license)

> **rus-bus** is the internal pub/sub message bus of the `rus` robotics
> runtime: typed topics, `Arc`-wrapped payloads (zero-copy fan-out to
> many subscribers), tokio-async delivery, and backpressure.

## Features

- Typed `Publisher<T>` / `Subscriber<T>` with compile-time topic safety.
- Zero-copy fan-out via `Arc<T>` — one allocation per published message,
  N reads.
- Tokio-async delivery with bounded channels and explicit backpressure.
- Topic registry keyed by both name and Rust type id.
- No external dependency on DDS or ROS 2; ROS interop is the separate
  [`rus-ros2`](../rus-ros2/README.md) bridge.

## Quickstart

```toml
[dependencies]
rus-bus = "0.1"
rus-core = "0.1"
```

```rust
use rus_bus::TopicRegistry;
use rus_core::Message;
use std::sync::Arc;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct Tick(u64);
impl Message for Tick {}

#[tokio::main]
async fn main() {
    let bus = TopicRegistry::new();
    let publisher = bus.publisher::<Tick>("/clock").await.unwrap();
    let mut sub = bus.subscriber::<Tick>("/clock").await.unwrap();
    publisher.publish(Arc::new(Tick(42))).await.unwrap();
    let msg = sub.recv().await.unwrap();
    assert_eq!(msg.0, 42);
}
```

## Related crates

- [`rus-core`](../rus-core/README.md) — the `Message` trait.
- [`rus-ros2`](../rus-ros2/README.md) — selective bridge from the
  internal bus to external ROS 2 topics.
- [`rus-runtime`](../rus-runtime/README.md) — instantiates the bus.

## License

Licensed under either of [MIT](../../LICENSE-MIT) or
[Apache 2.0](../../LICENSE-APACHE), at your option.
