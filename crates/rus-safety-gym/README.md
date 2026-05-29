# rus-safety-gym — PyO3 bridge to Gymnasium and Safety-Gymnasium

[![Crates.io](https://img.shields.io/crates/v/rus-safety-gym.svg)](https://crates.io/crates/rus-safety-gym)
[![Docs.rs](https://docs.rs/rus-safety-gym/badge.svg)](https://docs.rs/rus-safety-gym)
[![CI](https://github.com/Skelf-Research/rus/actions/workflows/ci.yml/badge.svg)](https://github.com/Skelf-Research/rus/actions/workflows/ci.yml)
[![MSRV](https://img.shields.io/badge/MSRV-1.75-orange.svg)](https://github.com/Skelf-Research/rus#minimum-supported-rust-version)
[![License](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue.svg)](#license)

> **rus-safety-gym** is a thin PyO3 bridge that lets a Rust agent — typically
> one from [`rus-rl`](../rus-rl/README.md) — run against any
> [`gymnasium.Env`](https://gymnasium.farama.org/) or
> [`safety-gymnasium.Env`](https://safety-gymnasium.readthedocs.io/), with
> the **`info["cost"]`** CMDP signal surfaced as a first-class field on
> every step result.

This is the integration point for **apples-to-apples comparison against
published Safety-Gymnasium baselines** — Paper 2 §3.7. The bridge ships
independently of safety-gymnasium so it works against stock Gymnasium
(CartPole, etc.) out of the box; safety-gymnasium picks up automatically
once its system-level dependencies (MuJoCo, SDL2 for the pygame transitive)
are installed.

## Why `rus-safety-gym`?

- **One bridge, two ecosystems.** `GymnasiumEnv::make` for stock
  Gymnasium; `GymnasiumEnv::make_safety` for safety-gymnasium — identical
  step / reset shape, same `CmdpStep` outputs.
- **First-class cost signal.** `CmdpStep { obs, reward, cost, terminated,
  truncated }` — `cost` is read from `info["cost"]` when present
  (Safety-Gymnasium) and defaults to `0.0` otherwise.
- **Zero Python boilerplate at the call site.** `pyo3 = "0.22"` with
  `auto-initialize`: the Python interpreter starts on first use, no
  explicit GIL juggling in user code.
- **Tested out of the box.** A CartPole-v1 round-trip is part of the
  test suite; the SafetyPointCircle1-v0 test is gated on
  `safety_gymnasium` being importable and gracefully skips otherwise.

## Quickstart

```toml
[dependencies]
rus-safety-gym = "0.1"
```

```rust
use rus_safety_gym::GymnasiumEnv;

fn main() -> pyo3::PyResult<()> {
    let env = GymnasiumEnv::make("CartPole-v1")?;
    let obs = env.reset()?;
    println!("initial obs: {:?}", obs);
    for _ in 0..50 {
        let step = env.step(0)?;
        if step.terminated || step.truncated {
            env.reset()?;
        }
    }
    Ok(())
}
```

Safety-Gymnasium variant (once you have the package installed):

```rust
let env = rus_safety_gym::GymnasiumEnv::make_safety("SafetyPointCircle1-v0")?;
let step = env.step(0)?;
assert!(step.cost >= 0.0); // CMDP cost surfaced from info["cost"]
```

## Caveats and scope

- **Single-threaded.** PyO3 + the Python GIL preclude parallel `step`
  calls from multiple threads. Vector envs are future work.
- **Safety-Gymnasium install requires system deps.** safety-gymnasium
  pulls in pygame which needs SDL2 development headers on Linux; we
  document this honestly in
  [Paper 2 §Limitations](../../../rus-paper/paper2-shielded-rl/main.tex)
  and in the test guard.
- **Discrete and continuous.** `discrete_action_count()` returns
  `Some(n)` for `Discrete(n)`; continuous spaces need a Gaussian-policy
  adapter (planned alongside the faithful continuous-action PPO).

## Related crates

- [`rus-rl`](../rus-rl/README.md) — the safe-RL crate whose agents this
  bridge connects to external envs.
- Upstream Python: [`gymnasium`](https://gymnasium.farama.org/),
  [`safety-gymnasium`](https://safety-gymnasium.readthedocs.io/).

## License

Licensed under either of [MIT](../../LICENSE-MIT) or
[Apache 2.0](../../LICENSE-APACHE), at your option.
