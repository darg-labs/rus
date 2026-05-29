# rus-learning — experience capture, episode storage, model registry

[![Crates.io](https://img.shields.io/crates/v/rus-learning.svg)](https://crates.io/crates/rus-learning)
[![Docs.rs](https://docs.rs/rus-learning/badge.svg)](https://docs.rs/rus-learning)
[![CI](https://github.com/Skelf-Research/rus/actions/workflows/ci.yml/badge.svg)](https://github.com/Skelf-Research/rus/actions/workflows/ci.yml)
[![MSRV](https://img.shields.io/badge/MSRV-1.75-orange.svg)](https://github.com/Skelf-Research/rus#minimum-supported-rust-version)
[![License](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue.svg)](#license)

> **rus-learning** is the deterministic-logging + model-registry layer
> behind the `rus` runtime's continuous-learning story. Skill / plan /
> reasoning events are written to versioned episode archives with
> checksum verification; model artifacts are loaded through a registry
> with shadow-mode evaluation paths.

## Features

- `ExperienceLogger` recording every skill / plan / reasoning event,
  flushed via [`rus-bus`](../rus-bus/README.md) into rolling storage.
- `Episode` archives — `flate2`-compressed, `sha2`-checksummed.
- `EpisodeStore` with rolling retention and per-episode metadata.
- `ModelRegistry` for versioned model artifacts; shadow-mode loaders
  so you can evaluate a new policy alongside production.

## Quickstart

```toml
[dependencies]
rus-learning = "0.1"
```

```rust
use rus_learning::{Episode, ExperienceLogger};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let logger = ExperienceLogger::open("episodes/", /* keep_last */ 50).await?;
    let mut episode = Episode::new("nav_run_001");
    episode.record(serde_json::json!({"kind": "skill_invoked", "name": "pick"}));
    logger.save(episode).await?;
    Ok(())
}
```

## Related crates

- [`rus-skills`](../rus-skills/README.md), [`rus-bus`](../rus-bus/README.md),
  [`rus-rl`](../rus-rl/README.md) (RL artifacts go through the same registry).
- See [`docs/learning.md`](../../docs/learning.md).

## License

Licensed under either of [MIT](../../LICENSE-MIT) or
[Apache 2.0](../../LICENSE-APACHE), at your option.
