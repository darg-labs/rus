# rus-core — foundation traits for the rus robotics runtime

[![Crates.io](https://img.shields.io/crates/v/rus-core.svg)](https://crates.io/crates/rus-core)
[![Docs.rs](https://docs.rs/rus-core/badge.svg)](https://docs.rs/rus-core)
[![CI](https://github.com/Skelf-Research/rus/actions/workflows/ci.yml/badge.svg)](https://github.com/Skelf-Research/rus/actions/workflows/ci.yml)
[![MSRV](https://img.shields.io/badge/MSRV-1.75-orange.svg)](https://github.com/Skelf-Research/rus#minimum-supported-rust-version)
[![License](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue.svg)](#license)

> **rus-core** is the foundation crate of the `rus` robotics workspace:
> the `Component` trait, the `Message` marker, `ComponentContext`,
> `ExecutorAffinity`, and the shared error model. Every other rus crate
> depends on it; it depends on nothing else in the workspace.

## Features

- Async `Component` lifecycle (`init` → `start` → `stop`).
- Marker `Message` trait for typed pub/sub payloads (works with
  [`rus-derive`](../rus-derive/README.md)'s `#[derive(Message)]`).
- `ComponentContext` exposing logging, bus handles, and the current
  executor affinity.
- `ExecutorAffinity` enum (`Control` / `Perception` / `Cognitive` /
  `Learning` / `RosBridge`) used by [`rus-executor`](../rus-executor/README.md)
  for routing.
- Shared error types (`thiserror`-based).

## Quickstart

```toml
[dependencies]
rus-core = "0.1"
```

```rust
use rus_core::prelude::*;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct Ping(u32);

impl Message for Ping {}
```

## Related crates

- [`rus-bus`](../rus-bus/README.md), [`rus-executor`](../rus-executor/README.md),
  [`rus-skills`](../rus-skills/README.md) — direct consumers.
- [`rus-runtime`](../rus-runtime/README.md) — wires it all up.

## License

Licensed under either of [MIT](../../LICENSE-MIT) or
[Apache 2.0](../../LICENSE-APACHE), at your option.
