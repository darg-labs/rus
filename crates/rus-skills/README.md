# rus-skills — skill system and plan executor with JSON-Schema tool definitions

[![Crates.io](https://img.shields.io/crates/v/rus-skills.svg)](https://crates.io/crates/rus-skills)
[![Docs.rs](https://docs.rs/rus-skills/badge.svg)](https://docs.rs/rus-skills)
[![CI](https://github.com/Skelf-Research/rus/actions/workflows/ci.yml/badge.svg)](https://github.com/Skelf-Research/rus/actions/workflows/ci.yml)
[![MSRV](https://img.shields.io/badge/MSRV-1.75-orange.svg)](https://github.com/Skelf-Research/rus#minimum-supported-rust-version)
[![License](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue.svg)](#license)

> **rus-skills** is the unit of capability in the `rus` runtime. A
> *skill* is an async function with a typed input / output schema; a
> *plan* is an executable sequence of skill invocations. Each skill
> exposes a JSON Schema that downstream LLM routers (see
> [`rus-reasoning`](../rus-reasoning/README.md)) consume as a tool
> definition.

## Features

- `Skill` trait with typed schema, async execution, and cancellation.
- `SkillManager` for registration, lookup, and per-invocation logging.
- `Plan` + `PlanExecutor` with feedback channels and pre/post conditions.
- JSON-Schema generation via `schemars` so the LLM router gets a
  ready-to-pass `ToolDefinition`.

## Quickstart

```toml
[dependencies]
rus-skills = "0.1"
```

```rust
use rus_skills::{Skill, SkillManager, SkillSchema};
use schemars::JsonSchema;

#[derive(serde::Deserialize, JsonSchema)]
struct PickInput { object: String }

#[derive(serde::Serialize, JsonSchema)]
struct PickOutput { grasped: bool }

struct PickSkill;

#[async_trait::async_trait]
impl Skill for PickSkill {
    fn name(&self) -> &str { "pick" }
    fn schema(&self) -> SkillSchema { SkillSchema::for_skill::<PickInput, PickOutput>() }
    async fn invoke(&self, input: serde_json::Value) -> anyhow::Result<serde_json::Value> {
        let _: PickInput = serde_json::from_value(input)?;
        Ok(serde_json::to_value(PickOutput { grasped: true })?)
    }
}
```

## Related crates

- [`rus-core`](../rus-core/README.md), [`rus-ros2`](../rus-ros2/README.md),
  [`rus-reasoning`](../rus-reasoning/README.md), [`rus-security`](../rus-security/README.md),
  [`rus-asp`](../rus-asp/README.md), [`rus-neuroplan`](../rus-neuroplan/README.md).

See [`docs/skills-and-plans.md`](../../docs/skills-and-plans.md) for the
canonical schemas.

## License

Licensed under either of [MIT](../../LICENSE-MIT) or
[Apache 2.0](../../LICENSE-APACHE), at your option.
