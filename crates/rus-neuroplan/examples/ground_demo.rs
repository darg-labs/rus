//! End-to-end GROUND demo: natural language → gpt-oss:120b synthesis →
//! domain-checked grounding → Clingo → validated plan, with full trace.
//!
//! ```bash
//! set -a; . ./.env; set +a
//! export CLINGO_PATH="$PWD/tools/clingo"
//! cargo run -p rus-neuroplan --example ground_demo
//! ```

use rus_asp::{Action, AspSolver, Domain, Fluent, SolverConfig, TypeDef};
use rus_neuroplan::{GroundConfig, GroundPlanner};
use rus_reasoning::OllamaProvider;
use std::sync::Arc;

const BLOCKS_RULES: &str = r#"
% Blocks-world action rules (object-quantified).
action(pickup(X)) :- block(X).
action(putdown(X)) :- block(X).
action(stack(X,Y)) :- block(X), block(Y), X != Y.
action(unstack(X,Y)) :- block(X), block(Y), X != Y.

% one action per step
:- occurs(A, T), occurs(B, T), A != B.

:- occurs(pickup(X), T), not holds(clear(X), T).
:- occurs(pickup(X), T), not holds(ontable(X), T).
:- occurs(pickup(X), T), not holds(handempty, T).
holds(holding(X), T+1) :- occurs(pickup(X), T).
-holds(ontable(X), T+1) :- occurs(pickup(X), T).
-holds(clear(X), T+1) :- occurs(pickup(X), T).
-holds(handempty, T+1) :- occurs(pickup(X), T).

:- occurs(putdown(X), T), not holds(holding(X), T).
holds(ontable(X), T+1) :- occurs(putdown(X), T).
holds(clear(X), T+1) :- occurs(putdown(X), T).
holds(handempty, T+1) :- occurs(putdown(X), T).
-holds(holding(X), T+1) :- occurs(putdown(X), T).

:- occurs(stack(X,Y), T), not holds(holding(X), T).
:- occurs(stack(X,Y), T), not holds(clear(Y), T).
holds(on(X,Y), T+1) :- occurs(stack(X,Y), T).
holds(clear(X), T+1) :- occurs(stack(X,Y), T).
holds(handempty, T+1) :- occurs(stack(X,Y), T).
-holds(holding(X), T+1) :- occurs(stack(X,Y), T).
-holds(clear(Y), T+1) :- occurs(stack(X,Y), T).

:- occurs(unstack(X,Y), T), not holds(on(X,Y), T).
:- occurs(unstack(X,Y), T), not holds(clear(X), T).
:- occurs(unstack(X,Y), T), not holds(handempty, T).
holds(holding(X), T+1) :- occurs(unstack(X,Y), T).
holds(clear(Y), T+1) :- occurs(unstack(X,Y), T).
-holds(on(X,Y), T+1) :- occurs(unstack(X,Y), T).
-holds(clear(X), T+1) :- occurs(unstack(X,Y), T).
-holds(handempty, T+1) :- occurs(unstack(X,Y), T).
"#;

fn blocks_domain() -> Domain {
    Domain::new("blocksworld")
        .with_description("Blocks world: a one-armed robot stacks and unstacks blocks on a table.")
        .with_type(TypeDef::new("block")) // instances come from the problem
        .with_fluent(
            Fluent::new("on")
                .with_parameter("x", "block")
                .with_parameter("y", "block")
                .with_description("block x is directly on block y"),
        )
        .with_fluent(
            Fluent::new("ontable")
                .with_parameter("x", "block")
                .with_description("block x is on the table"),
        )
        .with_fluent(
            Fluent::new("clear")
                .with_parameter("x", "block")
                .with_description("nothing is on block x"),
        )
        .with_fluent(
            Fluent::new("holding")
                .with_parameter("x", "block")
                .with_description("the arm is holding block x"),
        )
        .with_fluent(Fluent::new("handempty").with_description("the arm holds nothing"))
        .with_action(
            Action::new("pickup")
                .with_parameter("x", "block")
                .with_description("pick a clear block up off the table (arm must be empty)"),
        )
        .with_action(
            Action::new("putdown")
                .with_parameter("x", "block")
                .with_description("put the held block down on the table"),
        )
        .with_action(
            Action::new("stack")
                .with_parameter("x", "block")
                .with_parameter("y", "block")
                .with_description("place the held block x onto clear block y"),
        )
        .with_action(
            Action::new("unstack")
                .with_parameter("x", "block")
                .with_parameter("y", "block")
                .with_description("pick block x up off block y (x must be clear)"),
        )
        .with_raw_asp(BLOCKS_RULES)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter("rus_neuroplan=debug,warn")
        .try_init()
        .ok();

    let clingo = std::env::var("CLINGO_PATH").unwrap_or_else(|_| "clingo".to_string());
    let solver = AspSolver::with_config(
        SolverConfig::default()
            .with_clingo_path(clingo)
            .with_time_limit(10),
    )?;

    let provider = Arc::new(OllamaProvider::from_env()?);
    let planner = GroundPlanner::new(provider, solver, GroundConfig::default());
    let domain = blocks_domain();

    let goal = "Blocks a, b and c all start on the table. \
                Stack them into a single tower with a on top of b, and b on top of c.";
    println!("GOAL: {goal}\n");

    let result = planner.plan(goal, None, &domain).await?;

    println!("OUTCOME: {:?}  success={}", result.outcome, result.success);
    println!("\nTRACE:");
    for (i, t) in result.trace.iter().enumerate() {
        println!("  {}. {}", i + 1, t);
    }
    println!("\nPLAN STEPS:");
    for s in &result.plan_steps {
        println!("  t={}: {}", s.time, s.action);
    }
    if let Some(v) = &result.validation {
        println!(
            "\nVALIDATION: valid={} executable={} goals={} constraints={} ({})",
            v.valid, v.executable, v.goals_achieved, v.constraints_satisfied, v.detail
        );
    }
    if let Some(c) = &result.certificate {
        println!(
            "\nCERTIFICATE: domain={} hash={} optimal={} goals={:?}",
            c.domain, c.domain_hash, c.optimal, c.satisfied_goals
        );
    }
    let m = &result.metrics;
    println!(
        "\nMETRICS: llm_calls={} grounding_repairs={} conflict_repairs={} horizon_bumps={} \
         solver_calls={} tokens(in/out)={}/{} total_ms={}",
        m.llm_calls,
        m.grounding_repairs,
        m.conflict_repairs,
        m.horizon_bumps,
        m.solver_calls,
        m.input_tokens,
        m.output_tokens,
        m.total_ms
    );
    Ok(())
}
