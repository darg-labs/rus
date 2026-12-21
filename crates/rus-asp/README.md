# rus-asp — Answer Set Programming for Rust, via Clingo

[![Crates.io](https://img.shields.io/crates/v/rus-asp.svg)](https://crates.io/crates/rus-asp)
[![Docs.rs](https://docs.rs/rus-asp/badge.svg)](https://docs.rs/rus-asp)
[![CI](https://github.com/darg-labs/rus/actions/workflows/ci.yml/badge.svg)](https://github.com/darg-labs/rus/actions/workflows/ci.yml)
[![MSRV](https://img.shields.io/badge/MSRV-1.89-orange.svg)](https://github.com/darg-labs/rus#minimum-supported-rust-version)
[![License](https://img.shields.io/badge/license-MIT%2FApache--2.0-blue.svg)](#license)

> **rus-asp** is a Rust integration of **Answer Set Programming** built on
> **Clingo**. It ships a typed domain model, an anytime async solver, a
> domain-checked grounding validator that catches LLM-emitted predicate
> errors *before* solving, and an unsat-core / conflict extractor that
> turns "UNSAT" into actionable feedback.

ASP is the symbolic backbone of the `rus` workspace. Both
[`rus-neuroplan`](../rus-neuroplan/README.md) (Paper 1's LLM→ASP planner)
and [`rus-rl`](../rus-rl/README.md) (Paper 2's safety shield) sit on top
of `rus-asp`. The crate is usable on its own as a high-level Clingo
front-end for Rust services that need constraint-satisfying planning.

## Why `rus-asp`?

- **Typed domain model.** First-class `Domain`, `Fluent`, `Action`,
  `Constraint`, `TypeDef` — no string-typing your way through ASP.
- **Grounding validator with "Did you mean?".** Catches unknown fluents,
  arity mismatches, and undeclared object constants *before* invoking
  Clingo, with Levenshtein suggestions an LLM can feed back into repair.
- **Anytime async solving.** `AspSolver::solve(...)` runs Clingo as a
  subprocess with a configurable wall-clock deadline; the best answer set
  within budget is returned.
- **NL→Shield constraint expressions.** `Domain::validate_constraint_expression`
  validates a raw ASP denial body against the domain vocabulary — the same
  check `rus-neuroplan::SafetyConstraintSynthesizer` uses to ground
  LLM-emitted safety rules.
- **Independent plan validator.** Re-runs the produced plan against the
  solver to verify it is executable, achieves the goals, and respects the
  hard constraints — a "trust but verify" hook. It checks plans against
  the encoded rules only; it is not a safety certification.

## Quickstart

```toml
[dependencies]
rus-asp = "0.1"
```

```rust
use rus_asp::{AspSolver, Domain, Fluent, Action, PlanningProblem, SolverConfig};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let domain = Domain::new("blocks")
        .with_fluent(Fluent::new("on").with_parameter("x", "block").with_parameter("y", "block"))
        .with_fluent(Fluent::new("clear").with_parameter("x", "block"))
        .with_action(Action::new("stack").with_parameter("x", "block").with_parameter("y", "block"));

    let problem = PlanningProblem::new("tower")
        .with_initial_fact("clear(a)").with_initial_fact("clear(b)")
        .with_goal("on(a,b)");

    let solver = AspSolver::new(SolverConfig::default()
        .with_clingo_path("/usr/bin/clingo")
        .with_time_limit(10));
    let plan = solver.solve(&domain, &problem).await?;
    println!("{:?}", plan);
    Ok(())
}
```

## Highlights

- `Domain::validate_schema(&schema)` — domain-checked grounding for
  LLM-emitted planning problems.
- `Domain::validate_constraint_expression(":- holds(at((3,3)), T).")` —
  validates a raw ASP denial body for the NL→Shield path.
- `AspSolver::validate_plan(...)` — independent re-check of a produced
  plan against the solver.

## Clingo install

`rus-asp` shells out to `clingo`; we recommend the user-local pip install:

```bash
pip install --user clingo
which clingo   # ~/.local/bin/clingo
export CLINGO_PATH=$HOME/.local/bin/clingo
```

The wrapping is documented in [`docs/getting-started.md`](../../docs/getting-started.md).

## Examples

```bash
cargo run -p rus-asp --example conflict_smoke
```

Triggers an unsat scenario and prints the conflict extractor's output —
the same structured signal `rus-neuroplan`'s repair loop consumes.

## Related crates

- [`rus-neuroplan`](../rus-neuroplan/README.md) — the LLM-driven planner
  that drives this crate end-to-end.
- [`rus-rl`](../rus-rl/README.md) — the safe-RL substrate that synthesises
  its shield from the same kind of ASP domain.
- [`rus-reasoning`](../rus-reasoning/README.md) — the `LlmProvider` trait
  for emit/repair loops.
- [`rus-skills`](../rus-skills/README.md) — the action / skill model that
  ASP plans target.

## License

Licensed under either of [MIT](../../LICENSE-MIT) or
[Apache 2.0](../../LICENSE-APACHE), at your option.
