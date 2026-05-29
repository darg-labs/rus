# rus-bench — benchmark harness for the GROUND baseline matrix

[![Crates.io](https://img.shields.io/crates/v/rus-bench.svg)](https://crates.io/crates/rus-bench)
[![Docs.rs](https://docs.rs/rus-bench/badge.svg)](https://docs.rs/rus-bench)
[![CI](https://github.com/Skelf-Research/rus/actions/workflows/ci.yml/badge.svg)](https://github.com/Skelf-Research/rus/actions/workflows/ci.yml)
[![MSRV](https://img.shields.io/badge/MSRV-1.75-orange.svg)](https://github.com/Skelf-Research/rus#minimum-supported-rust-version)
[![License](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue.svg)](#license)

> **rus-bench** is the benchmark harness behind **Paper 1 — GROUND**. It
> sweeps a five-baseline ladder (B0 → B5) across multiple LLM models, gold
> planning tasks, and seeds, scores each run against the
> [`rus-asp`](../rus-asp/README.md) plan validator, and writes a JSONL
> stream that an analysis pipeline turns into the paper's LaTeX tables.

The crate is a binary (`rus-bench`) plus a few public helpers; if you only
need to reproduce Paper 1's numbers, you run it from the command line.

## Why `rus-bench`?

- **Apples-to-apples baselines.** B0 single-shot, B2 generic re-prompt,
  B3 grounded re-prompt, **B4 GROUND** (the full closed loop), B5 oracle.
- **Multi-model matrix.** Any model exposed by
  [`rus-reasoning`](../rus-reasoning/README.md)'s `LlmProvider`. The
  Paper 1 matrix uses a uniform 5-model × 11-task grid against Ollama
  Cloud (`gpt-oss:120b`, `gemma3:4b/12b/27b`, `gpt-oss:20b`).
- **Gold tasks with verified plans.** Each task ships with a reference
  plan validated by the solver; the validator (not the LLM) decides if
  a baseline succeeded.
- **JSONL output.** One row per (baseline, task, model, seed) — straight
  into pandas / DuckDB / your analysis tool of choice.
- **Anytime deadlines, configurable budgets.** Per-task wall-clock and
  per-call LLM-token budgets are first-class.

## Quickstart

```bash
cargo install --path crates/rus-bench
export OLLAMA_API_KEY=...   # from your Ollama Cloud account
export CLINGO_PATH=$HOME/.local/bin/clingo

rus-bench \
  --domain blocksworld \
  --baselines B0,B2,B3,B4 \
  --models gpt-oss:120b,gemma3:12b \
  --seeds 1,2,3 \
  --deadline 30s \
  --out results/matrix.jsonl
```

Analyse:

```bash
python benchmarks/analysis/aggregate.py results/matrix.jsonl
```

## Output schema

Each JSONL row is one cell of the matrix:

```json
{
  "baseline": "B4",
  "task": "blocksworld/three_tower",
  "model": "gpt-oss:120b",
  "seed": 1,
  "deadline_secs": 30,
  "validity": "Solved",
  "plan_steps": ["pickup(a)", "stack(a, b)", "pickup(c)", "stack(c, a)"],
  "metrics": { "llm_calls": 2, "grounding_repairs": 1, "solver_calls": 2, "wall_clock_ms": 8421 }
}
```

## Headline (Paper 1)

The Paper 1 results table is built from the matrix above. The headline
ordering for plan-validity is consistently **B4 > B3 > B2 > B0** across
non-trivial tasks, with B5 as the upper bound — see the rendered tables
in the companion `rus-paper` repo and the paper's §4.

## Related crates

- [`rus-neuroplan`](../rus-neuroplan/README.md) — the GROUND planner
  this harness drives.
- [`rus-asp`](../rus-asp/README.md) — the validator that scores produced plans.
- [`rus-reasoning`](../rus-reasoning/README.md) — provider abstraction +
  model adapters.
- [`rus-skills`](../rus-skills/README.md) — action / skill model that the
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
