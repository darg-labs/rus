# rus-security — SROS2, secrets, audit logging, and dual-authorization

[![Crates.io](https://img.shields.io/crates/v/rus-security.svg)](https://crates.io/crates/rus-security)
[![Docs.rs](https://docs.rs/rus-security/badge.svg)](https://docs.rs/rus-security)
[![CI](https://github.com/Skelf-Research/rus/actions/workflows/ci.yml/badge.svg)](https://github.com/Skelf-Research/rus/actions/workflows/ci.yml)
[![MSRV](https://img.shields.io/badge/MSRV-1.75-orange.svg)](https://github.com/Skelf-Research/rus#minimum-supported-rust-version)
[![License](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue.svg)](#license)

> **rus-security** is the security envelope around the `rus` runtime:
> SROS2 identity hooks, zeroizing secret storage, key management,
> dual-authorization for critical skills, and HMAC-signed audit logs.

## Features

- `SecurityContext` carrying caller identity through every skill / plan
  invocation.
- `SecretStore` with `zeroize` + `secrecy` so plaintext never lingers
  after use.
- `KeyStore` (Ring-backed) for SROS2 certificate handling.
- `AuthorizationManager` with policy-driven single / dual-auth gates.
- `AuditLog` — HMAC-signed, append-only, tamper-evident.
- Designed for safety-critical use; pairs with [`rus-logging`](../rus-logging/README.md)'s
  secret-redaction layer.

## Quickstart

```toml
[dependencies]
rus-security = "0.1"
```

```rust
use rus_security::{AuditLog, SecretStore};

fn main() -> anyhow::Result<()> {
    let store = SecretStore::open("secrets.toml")?;
    let audit = AuditLog::new("audit.log")?;
    let token = store.get("ollama_api_key")?;
    audit.record("provider_call", "rus-reasoning", "ollama-cloud").await?;
    // `token` is zeroized when dropped.
    Ok(())
}
```

## Related crates

- [`rus-skills`](../rus-skills/README.md) — skill-level authorisation.
- [`rus-reasoning`](../rus-reasoning/README.md) — tool-call interception
  hook plugs into `AuthorizationManager`.
- [`rus-logging`](../rus-logging/README.md) — companion secret-redaction
  layer.

## License

Licensed under either of [MIT](../../LICENSE-MIT) or
[Apache 2.0](../../LICENSE-APACHE), at your option.
