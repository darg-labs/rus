# rus-logging — structured logging with automatic secret redaction

[![Crates.io](https://img.shields.io/crates/v/rus-logging.svg)](https://crates.io/crates/rus-logging)
[![Docs.rs](https://docs.rs/rus-logging/badge.svg)](https://docs.rs/rus-logging)
[![CI](https://github.com/Skelf-Research/rus/actions/workflows/ci.yml/badge.svg)](https://github.com/Skelf-Research/rus/actions/workflows/ci.yml)
[![MSRV](https://img.shields.io/badge/MSRV-1.75-orange.svg)](https://github.com/Skelf-Research/rus#minimum-supported-rust-version)
[![License](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue.svg)](#license)

> **rus-logging** wires `tracing` for the `rus` runtime: structured JSON
> for fleet ingestion, pretty console for dev, and **automatic secret
> redaction** that scrubs API keys, tokens, and password-like fields from
> every log line.

## Features

- One-call setup (`init_subscriber(LogConfig::production())` /
  `LogConfig::dev()`).
- JSON output keyed by component / executor pool / event id.
- Regex-based secret redaction (`OLLAMA_API_KEY=...`,
  `password = "..."`, `Authorization: Bearer ...` and the common patterns)
  before serialisation.
- Plays nicely with `tracing::instrument` and async spans.

## Quickstart

```toml
[dependencies]
rus-logging = "0.1"
```

```rust
use rus_logging::{init_subscriber, LogConfig};

fn main() {
    init_subscriber(LogConfig::dev());
    tracing::info!(api_key = "sk-secret-leak", "loading model");
    // logs: "api_key=<redacted>" — the literal value never hits disk.
}
```

## Related crates

- [`rus-runtime`](../rus-runtime/README.md), [`rus-security`](../rus-security/README.md).

## License

Licensed under either of [MIT](../../LICENSE-MIT) or
[Apache 2.0](../../LICENSE-APACHE), at your option.
