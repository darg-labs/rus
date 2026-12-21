# rus-rl — safe reinforcement learning with an ASP-synthesised real-time shield

[![Crates.io](https://img.shields.io/crates/v/rus-rl.svg)](https://crates.io/crates/rus-rl)
[![Docs.rs](https://docs.rs/rus-rl/badge.svg)](https://docs.rs/rus-rl)
[![CI](https://github.com/darg-labs/rus/actions/workflows/ci.yml/badge.svg)](https://github.com/darg-labs/rus/actions/workflows/ci.yml)
[![MSRV](https://img.shields.io/badge/MSRV-1.89-orange.svg)](https://github.com/darg-labs/rus#minimum-supported-rust-version)
[![License](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue.svg)](#license)

> **rus-rl** is a Rust substrate for **safe reinforcement learning** with a
> formally synthesised **real-time safety shield**. The shield is compiled
> once from an Answer-Set-Programming model of the environment, enforced in
> `O(1)` at action-selection time, and guarantees **zero hard-constraint
> violations during training and deployment** — by construction.

Modern RL libraries optimise reward; production robots demand safety. `rus-rl`
closes that gap by sharing **one formal world model** between an offline ASP
synthesiser and an online RL agent: the planner that produces guaranteed plans
([`rus-neuroplan`](../rus-neuroplan/README.md)) and the shield that filters
policy actions are driven from the same Clingo encoding. The crate ships
multiple agents (tabular Q-learning, DQN, PPO, PPO-Lagrangian, two CPO
variants, IPPO, parameter-sharing MAPPO, strict CTDE MAPPO), four CMDP
environments, and a runnable demo for every flavour.

This crate is the implementation substrate of **Paper 2 — *Shielded Reinforcement
Learning via a Shared Answer-Set World Model*** (Sarkar 2026).

> **Standalone shield.** The safety shield is also published on its own as
> [haud](https://github.com/darg-labs/haud) (shield synthesis from answer-set
> rules, O(1) lookup, action masking, a Gymnasium wrapper and an LLM-planner
> adapter). rus will switch to depending on haud once both repositories are
> public; until then the shield code here is unchanged.

## Why `rus-rl`?

- **Zero training violations by construction.** The `KShield::is_safe(state, action)`
  check is a hash lookup; disallowed actions are masked out *before* sampling, so
  the policy distribution puts zero mass on them. Empirically verified across
  shielded DQN, shielded PPO, shielded MAPPO, and joint-shielded multi-agent runs.
- **Faithful CMDP baselines, not just toys.** Side-by-side PPO-Lagrangian and
  CPO (identity-Fisher + faithful natural-gradient with finite-difference
  Fisher-vector product + conjugate gradient + closed-form dual + KL line search).
- **Multi-agent first-class.** Independent PPO (IPPO), parameter-sharing MAPPO,
  and strict CTDE MAPPO with a separate centralised critic — all integrated
  with a step-time joint collision shield over the multi-robot warehouse.
- **Natural language → shield.** Through the companion `rus-neuroplan` /
  `rus-asp` crates, a one-sentence English safety rule (*"never enter cell (3, 3)
  while carrying a package"*) round-trips into a live ASP constraint and an
  updated shield in seconds.
- **Real-time numbers.** Shield synthesis ≤ 77 ms at `n = 12`, `k = 7`;
  runtime lookup median 35–43 ns (≈ 28 M ops/s) on a 2026 laptop.
  Re-measured on 2026-12-17: 68.5–71.9 ms and 27–43 ns over three runs
  ([`benchmarks/results/`](../../benchmarks/results)).
- **Deterministic and auditable.** SplitMix64 RNG; trajectories are
  seed-reproducible; tests verify the safety property by construction.

## Quickstart

```toml
[dependencies]
rus-rl = "0.1"
```

```rust
use rus_rl::{
    train_warehouse_ppo, KShield, PpoBaseline, PpoConfig,
    WarehouseConfig, WarehouseTrainConfig,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let env = WarehouseConfig::small_demo();
    let shield = KShield::synthesize(&env, /* k = */ 3);
    let metrics = train_warehouse_ppo(
        env,
        WarehouseTrainConfig::default(),
        PpoConfig::default(),
        /* rollout_len */ 256,
        Some(&shield),
        "shielded_ppo",
        PpoBaseline::Vanilla,
    )?;
    let violations: u32 = metrics.iter().map(|e| e.violations).sum();
    assert_eq!(violations, 0); // shielded PPO is structurally a 0-violation method
    Ok(())
}
```

## Headline results (Paper 2)

| Setting | Baseline | Violations | Notes |
|---|---|---|---|
| 6×6 hazard grid (200 ep) | unshielded DQN | 550 | exploratory + greedy violations |
| 6×6 hazard grid (200 ep) | reward-penalty DQN | 389 | reward shaping (`-50` per violation) |
| 6×6 hazard grid (200 ep) | **shielded DQN (k=1)** | **0** | ✅ by construction |
| 6×6 hazard grid (200 ep) | **shielded DQN (k=3)** | **0** | + multi-step trap analysis |
| `trap_demo` env | shield k=1 | 939 unsafe (s,a) | immediate violations only |
| `trap_demo` env | **shield k=3** | **2,375 unsafe (s,a)** | trap fixed-point catches 1,436 more |
| `trap_demo` env | **shield k=5** | **3,164 unsafe (s,a)** | even deeper traps |
| PointCircle CMDP (cost budget 25) | PPO | return 14.0, cost 23.6 | no constraint awareness |
| PointCircle CMDP | PPO-Lagrangian | return 8.2, cost 0.6 | textbook CMDP behaviour |
| PointCircle CMDP | **CPO (faithful FVP/CG)** | return 7.6, **cost 0.38** | natural gradient earns its cost |
| Two-robot warehouse (joint shield) | IPPO / MAPPO | **0 collisions** | per-agent shield alone does not |

## Examples

Every claim in the paper has a runnable demo:

| Demo | Topic |
|---|---|
| `shield_demo` | Tabular Q-learning on the hazard grid (the canonical 98 → 0 result) |
| `warehouse_dqn_demo` | DQN × 4 shield baselines × N seeds × M episodes; writes CSV |
| `warehouse_ppo_demo` | PPO + PPO-Lagrangian × shield variants |
| `point_circle_demo` | PointCircle CMDP × {PPO, PPO-Lag, CPO, faithful CPO} |
| `multi_warehouse_demo` | Two-robot warehouse × {IPPO, MAPPO} × {no, per-agent, joint} shield |
| `nl_to_shield_demo` | NL → ASP → validate → patch → shield diff (Ollama Cloud or `MockProvider`) |
| `shield_latency_bench` | Synthesis sweep + 10⁶ lookup latency measurement |

Run any of them with:

```bash
cargo run --release -p rus-rl --example <name>
```

## Related crates

- [`rus-neuroplan`](../rus-neuroplan/README.md) — companion grounded LLM
  planner; the two crates share an ASP world model.
- [`rus-asp`](../rus-asp/README.md) — the Clingo bridge + grounding validator
  the shield synthesiser leans on.
- [`rus-reasoning`](../rus-reasoning/README.md) — the `LlmProvider` trait that
  the NL → Shield demo uses.
- [`rus-safety-gym`](../rus-safety-gym/README.md) — PyO3 bridge for running
  agents against Gymnasium / Safety-Gymnasium envs.
- Upstream: [`candle-core`](https://crates.io/crates/candle-core),
  [`candle-nn`](https://crates.io/crates/candle-nn) — the neural-network
  primitives used by DQN, PPO, and the CPO variants.

## Citing

```bibtex
@unpublished{sarkar2026shieldedrl,
  author = {Dipankar Sarkar},
  title  = {Shielded Reinforcement Learning via a Shared Answer-Set World Model},
  year   = {2026}
}
```

## License

Licensed under either of [MIT](../../LICENSE-MIT) or
[Apache 2.0](../../LICENSE-APACHE), at your option.
