# rus-reasoning — pluggable LLM provider abstraction for Rust agents

[![Crates.io](https://img.shields.io/crates/v/rus-reasoning.svg)](https://crates.io/crates/rus-reasoning)
[![Docs.rs](https://docs.rs/rus-reasoning/badge.svg)](https://docs.rs/rus-reasoning)
[![CI](https://github.com/Skelf-Research/rus/actions/workflows/ci.yml/badge.svg)](https://github.com/Skelf-Research/rus/actions/workflows/ci.yml)
[![MSRV](https://img.shields.io/badge/MSRV-1.75-orange.svg)](https://github.com/Skelf-Research/rus#minimum-supported-rust-version)
[![License](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue.svg)](#license)

> **rus-reasoning** is the LLM provider layer used across the `rus` workspace:
> an async `LlmProvider` trait, a production `OllamaProvider`, a `MockProvider`
> for offline tests, multi-turn conversation management, structured tool-call
> definitions, and a tool-call interception hook for security policies.

It is the substrate that lets [`rus-neuroplan`](../rus-neuroplan/README.md)
(Paper 1's GROUND planner) and [`rus-rl`](../rus-rl/README.md)'s NL→Shield
demo swap LLM backends without touching call sites, and the place where
record/replay and tool-call governance live.

## Why `rus-reasoning`?

- **One trait, many backends.** `LlmProvider` covers `chat`, `chat_stream`,
  `supports_tools()`, `max_context_length()`. Plug in Ollama Cloud, a
  Mock for tests, or a caching provider — call sites don't change.
- **Structured tool calls.** `ToolDefinition` + `ToolChoice` + `ToolCall`
  mirror the OpenAI / Anthropic tool-use contract, so prompts written
  once work across providers.
- **Built-in `MockProvider`.** Queue tool calls + canned responses;
  perfect for unit tests of the GROUND loop without network I/O.
- **Tool-call interception.** `ToolRegistry` lets a security layer
  (e.g. [`rus-security`](../rus-security/README.md)) authorise or veto
  tool invocations before the agent runs them.
- **Streaming + backoff.** Stream-aware chat; built-in exponential
  backoff for transient HTTP errors.

## Quickstart

```toml
[dependencies]
rus-reasoning = "0.1"
```

Real call to Ollama Cloud:

```rust
use rus_reasoning::{LlmProvider, OllamaProvider};
use rus_reasoning::provider::LlmRequestBuilder;
use std::sync::Arc;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let provider: Arc<dyn LlmProvider> = Arc::new(OllamaProvider::from_env()?);
    let req = LlmRequestBuilder::new()
        .system("You are a concise robotics-engineer assistant.")
        .user("Why is real-time scheduling hard?")
        .max_tokens(256)
        .build();
    let resp = provider.chat(req).await?;
    println!("{}", resp.text().unwrap_or(""));
    Ok(())
}
```

Test without network using `MockProvider`:

```rust
use rus_reasoning::{LlmProvider, MockProvider, ToolCall};
use std::sync::Arc;

#[tokio::test]
async fn round_trip() {
    let mock = Arc::new(MockProvider::new());
    mock.queue_tool_call(ToolCall::new(
        "call-1", "emit_plan",
        serde_json::json!({ "steps": ["pickup(a)", "stack(a, b)"] }),
    ));
    // ... drive your code-under-test with the mock provider ...
}
```

## Providers

| Provider | Status | Notes |
|---|---|---|
| `OllamaProvider` | ✅ | Ollama Cloud + local Ollama; `OLLAMA_API_KEY` env var |
| `MockProvider` | ✅ | Queueable responses / tool calls for tests |
| Caching / record-replay | 🚧 | Stub present; full record/replay shipping with the Paper 1 reproducibility push |
| Anthropic | 🚧 | Adapter in progress |

## Examples

```bash
set -a; . ./.env; set +a
cargo run -p rus-reasoning --example ollama_smoke
```

## Related crates

- [`rus-neuroplan`](../rus-neuroplan/README.md) — primary user of the
  `LlmProvider` trait in the GROUND loop.
- [`rus-rl`](../rus-rl/README.md) — uses the same provider for the
  NL→Shield demo.
- [`rus-skills`](../rus-skills/README.md) — the skills the LLM router
  invokes via `ToolDefinition`.
- [`rus-security`](../rus-security/README.md) — tool-call authorisation
  hooks live here.

## License

Licensed under either of [MIT](../../LICENSE-MIT) or
[Apache 2.0](../../LICENSE-APACHE), at your option.
