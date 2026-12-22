# rus-rl — safe reinforcement learning with an ASP-synthesised real-time shield

[![Crates.io](https://img.shields.io/crates/v/rus-rl.svg)](https://crates.io/crates/rus-rl)
[![Docs.rs](https://docs.rs/rus-rl/badge.svg)](https://docs.rs/rus-rl)
[![CI](https://github.com/darg-labs/rus/actions/workflows/ci.yml/badge.svg)](https://github.com/darg-labs/rus/actions/workflows/ci.yml)
[![MSRV](https://img.shields.io/badge/MSRV-1.94-orange.svg)](https://github.com/darg-labs/rus#minimum-supported-rust-version)
[![License](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue.svg)](#license)

> **rus-rl** is a Rust substrate for **safe reinforcement learning** with a
> formally synthesised **real-time safety shield**. The shield is compiled
> once from a model of the environment, enforced in `O(1)` at
> action-selection time, and removes every action it marks unsafe before the
> policy samples. In the single-agent grid-warehouse demos in this crate that
> gives **zero hard-constraint violations during training** in every run we
> have recorded; the guarantee holds only relative to the model the shield is
> synthesised from, and has only been tested on these toy grid worlds.

Modern RL libraries optimise reward; a robot also has rules it must not
break. `rus-rl` explores sharing **one formal world model** between an offline
synthesiser and an online RL agent: the planner that produces solver-checked
plans ([`rus-neuroplan`](../rus-neuroplan/README.md)) and the shield that
filters policy actions are meant to be driven from the same encoding. The crate ships
multiple agents (tabular Q-learning, DQN, PPO, PPO-Lagrangian, two CPO
variants, IPPO, parameter-sharing MAPPO, strict CTDE MAPPO), four CMDP
environments, and a runnable demo for every flavour.

This crate is the implementation substrate of **Paper 2 — *Shielded Reinforcement
Learning via a Shared Answer-Set World Model*** (Sarkar 2026).

> **Standalone shield.** The safety shield is also published on its own as
> [haud](https://github.com/darg-labs/haud) (shield synthesis from answer-set
> rules, O(1) lookup, action masking, a Gymnasium wrapper and an LLM-planner
> adapter). The shield code in rus is unchanged; rus keeps its own copy for now.

## Why `rus-rl`?

- **Zero training violations on the single-agent demos.** The
  `KShield::is_safe(state, action)` check is a hash lookup; disallowed actions
  are masked out *before* sampling, so the policy puts zero mass on them.
  Shielded DQN and shielded PPO had 0 violations in every recorded run of the
  6×6 grid-warehouse demos, before and after the weights were seeded
  ([`receipts/rl/`](../../receipts/rl/summary.md)), and unit tests assert it.
  In the two-robot warehouse the joint shield gives 0 collisions and, since
  the fix for [#32](https://github.com/darg-labs/rus/issues/32), 0 per-robot
  hazard/battery violations. Before the fix it allowed 33 per-robot
  violations in the seeded run: the per-robot shield was synthesised only on
  the states one robot reaches alone, and allowed every action in the states
  only two robots produce ([write-up](../../docs/research/joint-shield-violations.md)).
  No IPPO baseline delivers a package in the demo budget, shielded or not.
- **Faithful CMDP baselines, not just toys.** Side-by-side PPO-Lagrangian and
  CPO (identity-Fisher + faithful natural-gradient with finite-difference
  Fisher-vector product + conjugate gradient + closed-form dual + KL line search).
- **Multi-agent first-class.** Independent PPO (IPPO), parameter-sharing MAPPO,
  and strict CTDE MAPPO with a separate centralised critic — all integrated
  with a step-time joint collision filter over the two-robot warehouse.
- **Natural language → shield.** Through the companion `rus-neuroplan` /
  `rus-asp` crates, a one-sentence English safety rule (*"never enter cell (3, 3)
  while carrying a package"*) round-trips into a live ASP constraint and an
  updated shield in seconds.
- **Latency.** Shield synthesis took 68.5–71.9 ms at `n = 12`, `k = 7` and
  the median runtime lookup 27–43 ns, over three runs on 2026-12-17 on a
  shared, loaded laptop ([`benchmarks/results/`](../../benchmarks/results),
  [`receipts/shield/`](../../receipts/shield)).
- **Bit-reproducible for a fixed seed.** Environments, tabular agents and
  the neural agents (DQN, PPO, PPO-Lagrangian, CPO, IPPO, MAPPO) use the
  SplitMix64 RNG, and network weights are initialised from the agent seed
  (`seeded_init`; candle's own CPU init RNG cannot be seeded). Two runs with
  the same seed give identical CSVs (`tests/determinism.rs`; checked at 1 and
  4 threads on one x86-64 machine, not across CPUs).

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

## Results

Re-run on 2026-12-21 with
[`benchmarks/run_rl_receipts.sh`](../../benchmarks/run_rl_receipts.sh)
(5 runs, 3 seeds each, CPU). The 5 runs gave byte-identical CSVs, so each
cell is one value. Every CSV, log and the summary are in
[`receipts/rl/`](../../receipts/rl/summary.md). Totals are summed over the
3 seeds and all training episodes.

These are one draw of initial weights per seed. Before the weights were
seeded, 5 reruns of the same seeds gave the ranges in the last column, so
the values are sensitive to initialisation: several new values lie outside
the old ranges, and orderings between the unshielded baselines (for example
PPO-Lagrangian against PPO on cost) are not robust. Only the zeros under the
shield are structural.

| Setting | Baseline | Result (seeded, identical in 5 runs) | Before seeding (5-run range) |
|---|---|---|---|
| 6×6 grid warehouse, DQN, 200 episodes × 3 seeds (`warehouse_dqn_demo`) | unshielded DQN | 432 violations | 484–575 |
| same | reward-penalty DQN (`-50` per violation) | 312 violations | 290–325 |
| same | **1-step shield DQN** | **0** | 0 |
| same | **k-step shield DQN (k=3)** | **0** | 0 |
| same, PPO, 150 episodes × 3 seeds (`warehouse_ppo_demo`) | PPO / reward-penalty PPO / PPO-Lagrangian | 450 / 322 / 449 violations | 314–448 / 166–268 / 296–440 |
| same | **1-step and k-step shield PPO** | **0** | 0 |
| `trap_demo` env (`shield_trap_counts`) | shield k=1 | 939 unsafe (s,a) pairs | same (deterministic) |
| same | shield k=3 | 3,312 unsafe (s,a) pairs, 2,373 more than k=1 | same |
| same | shield k=5 | 3,312 unsafe (s,a) pairs, no change from k=3 | same |
| PointCircle CMDP, 80 episodes × 3 seeds, mean of last 10 episodes (`point_circle_demo`) | PPO | return 31.70, cost 10.80 | 30.2–44.3 / 3.2–36.0 |
| same | PPO-Lagrangian | return 32.72, cost 27.83 | 2.8–42.6 / 0.6–17.7 |
| same | CPO (identity Fisher) | return 24.00, cost 21.47 | 9.3–33.3 / 0–10.9 |
| same | CPO (faithful FVP/CG) | return −7.35, cost 0 (does not learn in this budget) | −8.0 to −5.2 / 13.5–72.6 |
| Two-robot warehouse, IPPO, 80 episodes × 3 seeds (`multi_warehouse_demo`) | **joint shield** | **0 collisions, 0 per-robot violations** (33 before the #32 fix) | 0 / 14–120 (before the fix) |
| same | per-robot shield alone | 187 collisions, 0 per-robot violations (188 / 16 before the fix) | 153–207 collisions (before the fix) |
| same | unshielded / reward-penalty | 165 / 151 collisions; 78 / 92 per-robot violations | 111–172 collisions (unshielded) |
| same | all four | 0 packages delivered in 240 episodes | — |

The paper's own tables for these settings (different episode counts and
runs) are not reproduced here and their run files are not public, so they
are not quoted. The parameter-sharing and CTDE MAPPO joint-shield variants
are covered by unit tests (`test_mappo_joint_shield_zero_collisions`,
`test_ctde_with_joint_shield_avoids_collisions`), not by a demo run.

## Examples

Each demo below writes a CSV that `benchmarks/run_rl_receipts.sh` collects:

| Demo | Topic |
|---|---|
| `shield_demo` | Tabular Q-learning on the hazard grid (98 violations unshielded → 0 shielded; [receipt](../../receipts/shield/shield_demo-2026-12-17.log)) |
| `warehouse_dqn_demo` | DQN × 4 shield baselines × N seeds × M episodes; writes CSV |
| `warehouse_ppo_demo` | PPO + PPO-Lagrangian × shield variants |
| `point_circle_demo` | PointCircle CMDP × {PPO, PPO-Lag, CPO, faithful CPO} |
| `multi_warehouse_demo` | Two-robot warehouse × {IPPO, MAPPO} × {no, per-agent, joint} shield |
| `nl_to_shield_demo` | NL → ASP → validate → patch → shield diff (Ollama Cloud or `MockProvider`) |
| `shield_latency_bench` | Synthesis sweep + 10⁶ lookup latency measurement |
| `shield_trap_counts` | Unsafe (s,a) pairs of the k-step shield on `trap_demo` for k = 1, 3, 5 |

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
