# rus-neuroplan — GROUND: grounded neurosymbolic task planning

[![Crates.io](https://img.shields.io/crates/v/rus-neuroplan.svg)](https://crates.io/crates/rus-neuroplan)
[![Docs.rs](https://docs.rs/rus-neuroplan/badge.svg)](https://docs.rs/rus-neuroplan)
[![CI](https://github.com/darg-labs/rus/actions/workflows/ci.yml/badge.svg)](https://github.com/darg-labs/rus/actions/workflows/ci.yml)
[![MSRV](https://img.shields.io/badge/MSRV-1.89-orange.svg)](https://github.com/darg-labs/rus#minimum-supported-rust-version)
[![License](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue.svg)](#license)

> **rus-neuroplan** implements **GROUND** — *Grounded Neurosymbolic Task
> Planning* — a closed-loop pipeline where an **LLM acts as a formaliser**
> that emits an Answer-Set-Program of a planning problem, the program is
> **domain-checked** before solving, **Clingo** finds a plan or returns an
> unsat-core, and the **unsat-core guides the LLM's repair** until either a
> grounded plan is produced or the budget is exhausted.

`rus-neuroplan` is the implementation substrate of **Paper 1 — *Grounded
Neurosymbolic Task Planning: Domain-Checked LLM Synthesis with
Unsat-Core-Guided Repair*** (Sarkar 2026). The repair method is published
as *From Errors to Proofs* ([arXiv:2608.14771](https://arxiv.org/abs/2608.14771)),
evaluated there on 77 constraint problems. The companion Paper 2 reuses the
answer-set world model for the RL shield in [`rus-rl`](../rus-rl/README.md);
in this repository the 1-step shield is enumerated by Clingo, and the
k-step shield is a native Rust search cross-checked against a Clingo
encoding in its tests.

## Why `rus-neuroplan`?

- **LLM-as-formaliser, not LLM-as-planner.** The LLM only emits the formal
  problem; soundness comes from Clingo and the grounding validator. No
  hallucinated step ever leaves the loop without being checked.
- **Closed loop, not single-shot.** Goes well beyond `LLM → ASP → solver`:
  failures (unknown fluent, arity mismatch, unsat, conflict) feed back
  structured signals that the LLM uses to repair its emission.
- **Unsat-core-guided repair.** When Clingo returns UNSAT, the conflict
  extractor surfaces the minimum offending clauses to the model — far more
  actionable than "try again."
- **Anytime planning.** Configurable deadlines (`--deadline 1s` … `30s`);
  the solver returns the best plan within budget.
- **Self-verifying certificates.** Every successful plan ships with a
  `Certificate { domain_hash, initial_state, goals, constraints, answer_atoms,
  horizon }` so a regulator (or `rus-rl`'s shield) can re-verify without
  trusting the runtime.
- **Pluggable LLM provider.** Any
  [`rus-reasoning::LlmProvider`](../rus-reasoning/README.md) works:
  Ollama Cloud (the default for benchmarks), `MockProvider` for tests,
  caching providers for replayability.

## Quickstart

```toml
[dependencies]
rus-neuroplan = "0.1"
```

```rust
use rus_asp::{AspSolver, Domain, SolverConfig};
use rus_neuroplan::{GroundConfig, GroundPlanner};
use rus_reasoning::OllamaProvider;
use std::sync::Arc;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let solver = AspSolver::new(SolverConfig::default()
        .with_clingo_path(std::env::var("CLINGO_PATH")?));
    let provider = Arc::new(OllamaProvider::from_env()?);
    let planner = GroundPlanner::new(provider, solver, GroundConfig::default());
    let domain = blocks_world_domain();  // your `rus_asp::Domain`
    let result = planner.plan(
        "Stack blocks a, b, c into a tower with a on top of b on top of c.",
        /* context */ None,
        &domain,
    ).await?;
    println!("plan: {:?}", result.steps);
    println!("certificate: {:?}", result.certificate);
    Ok(())
}
```

## The GROUND loop

```
       natural-language goal
                │
                ▼
        ┌─────────────────┐
        │ LLM-as-formaliser│  ← emit_problem tool (rus-reasoning)
        └─────────────────┘
                │ ProblemGenerationSchema
                ▼
        ┌─────────────────┐
        │ grounding check │  ← rus-asp::Domain::validate_schema
        └─────────────────┘
        unknown fluent? ─► structured feedback ─► LLM repair (loop)
                │
                ▼
        ┌─────────────────┐
        │ Clingo (anytime)│  ← rus-asp::AspSolver
        └─────────────────┘
        UNSAT? ─► unsat-core ─► LLM conflict repair (loop)
                │
                ▼
        ┌─────────────────┐
        │ self-verifying  │  ← Certificate { domain_hash, atoms, … }
        │   certificate   │
        └─────────────────┘
```

## Headline results (Paper 1) — paper result, run file not public

Baselines on the bench harness ([`rus-bench`](../rus-bench/README.md)),
gpt-oss:120b on Ollama Cloud, multi-task suite. The JSONL from that run is
not in this repository and the hosted model cannot be pinned, so the
ordering below is the paper's qualitative result, not reproduced here
([`CLAIMS.md`](../../CLAIMS.md)). A local, pinned model path is in
[`docs/local-llm.md`](../../docs/local-llm.md):

| Baseline | What it does | Plan-validity rate |
|---|---|---|
| B0 single-shot | one LLM call → ASP → solve | low (varies by model/task) |
| B2 generic re-prompt | "the solver returned X, try again" | modest improvement |
| B3 grounded re-prompt | feedback includes domain vocabulary | larger improvement |
| **B4 GROUND** | grounding-check + unsat-core repair | **highest** (full loop) |
| B5 oracle | hand-crafted plan upper-bound | reference |

See [`rus-bench`'s README](../rus-bench/README.md) for the full matrix and
JSONL schema.

## Examples

```bash
set -a; . ./.env; set +a   # OLLAMA_API_KEY
export CLINGO_PATH="$PWD/tools/clingo"
cargo run -p rus-neuroplan --example ground_demo
```

No key? Run it against a local llama.cpp server and a pinned GGUF instead:
[`docs/local-llm.md`](../../docs/local-llm.md).

This walks a Blocksworld problem from English through the full GROUND
loop and prints the trace, the certificate, and the plan.

## Related crates

- [`rus-asp`](../rus-asp/README.md) — Clingo bridge, domain model,
  grounding validator, conflict extractor.
- [`rus-reasoning`](../rus-reasoning/README.md) — `LlmProvider` trait
  + Ollama + Mock + caching providers.
- [`rus-rl`](../rus-rl/README.md) — the safe-RL substrate that reuses the
  same ASP world model as a runtime shield.
- [`rus-bench`](../rus-bench/README.md) — benchmark harness for the
  B0–B5 baseline matrix.
- [`rus-skills`](../rus-skills/README.md) — the action / skill model the
  emitted plans target.

## Citing

```bibtex
@unpublished{sarkar2026ground,
  author = {Dipankar Sarkar},
  title  = {Grounded Neurosymbolic Task Planning: Domain-Checked {LLM}
            Synthesis with Unsat-Core-Guided Repair},
  year   = {2026}
}
```

## License

Licensed under either of [MIT](../../LICENSE-MIT) or
[Apache 2.0](../../LICENSE-APACHE), at your option.
