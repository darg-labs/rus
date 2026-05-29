# rus-config — TOML configuration parsing and validation for rus

[![Crates.io](https://img.shields.io/crates/v/rus-config.svg)](https://crates.io/crates/rus-config)
[![Docs.rs](https://docs.rs/rus-config/badge.svg)](https://docs.rs/rus-config)
[![CI](https://github.com/Skelf-Research/rus/actions/workflows/ci.yml/badge.svg)](https://github.com/Skelf-Research/rus/actions/workflows/ci.yml)
[![MSRV](https://img.shields.io/badge/MSRV-1.75-orange.svg)](https://github.com/Skelf-Research/rus#minimum-supported-rust-version)
[![License](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue.svg)](#license)

> **rus-config** parses and validates the `robot.toml` manifest used to
> configure every `rus` runtime. Strict schema: unknown keys, missing
> fields, and conflicting settings all surface as actionable errors
> before any executor or component starts.

## Features

- Typed `Manifest` struct mirroring the documented schema.
- Strict TOML parsing (rejects unknown keys; surface them to the user).
- Cross-field validation (e.g. executor thread counts vs available CPUs).
- Designed to be loaded by [`rus-runtime`](../rus-runtime/README.md) at
  startup.

## Quickstart

```toml
[dependencies]
rus-config = "0.1"
```

```rust
use rus_config::Manifest;

fn main() -> anyhow::Result<()> {
    let manifest = Manifest::from_file("robot.toml")?;
    manifest.validate()?;
    println!("loaded: {}", manifest.runtime.name);
    Ok(())
}
```

The full `robot.toml` schema is documented in
[`docs/configuration.md`](../../docs/configuration.md).

## Related crates

- [`rus-runtime`](../rus-runtime/README.md), [`rus-executor`](../rus-executor/README.md),
  [`rus-health`](../rus-health/README.md), [`rus-ros2`](../rus-ros2/README.md) —
  consumers of typed config sections.

## License

Licensed under either of [MIT](../../LICENSE-MIT) or
[Apache 2.0](../../LICENSE-APACHE), at your option.
