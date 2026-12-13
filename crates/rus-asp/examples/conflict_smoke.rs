//! Live check: solving, anytime deadline, and unsat-core (conflict) extraction.
//!
//! ```bash
//! export PATH="$PWD/tools:$PATH"   # clingo shim
//! cargo run -p rus-asp --example conflict_smoke
//! ```

use rus_asp::{AspSolver, Domain, Fluent, PlanStep, PlanningProblem, SolverConfig};

fn switch_domain() -> Domain {
    // Vocabulary (for grounding checks / LLM context) + the real rules as raw ASP,
    // written with proper variables rather than the naive structural encoder.
    Domain::new("switch")
        .with_fluent(Fluent::new("on"))
        .with_raw_asp(
            r#"
action(flip).
holds(on, T+1) :- occurs(flip, T), not holds(on, T), time(T), T < horizon.
-holds(on, T+1) :- occurs(flip, T), holds(on, T), time(T), T < horizon.
% at most one action per step
:- occurs(A, T), occurs(B, T), A != B.
"#,
        )
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let clingo = std::env::var("CLINGO_PATH").unwrap_or_else(|_| "clingo".to_string());
    let solver = AspSolver::with_config(SolverConfig::default().with_clingo_path(clingo))?;
    let domain = switch_domain();

    // (1) Satisfiable: turn the switch on within 3 steps.
    let sat = PlanningProblem::new("turn_on")
        .with_goal("on")
        .with_max_steps(3);
    let r = solver.solve(&domain, &sat).await?;
    println!(
        "[sat] success={} models={} actions={:?}",
        r.is_success(),
        r.parse_result.models_found,
        r.best_answer().map(|a| a.actions().len())
    );
    assert!(r.is_success(), "expected SAT for turn_on");

    // (2) Anytime deadline: same problem, 2s budget — still returns a valid plan.
    let anytime_solver = AspSolver::with_config(SolverConfig::default().with_time_limit(2))?;
    let r2 = anytime_solver.solve(&domain, &sat).await;
    match r2 {
        Ok(r) => println!("[anytime] success={} (within 2s budget)", r.is_success()),
        Err(e) => println!("[anytime] error (clingo path?): {e}"),
    }

    // (3) UNSAT via a conflicting hard constraint: forbid flipping, then require `on`.
    let unsat = PlanningProblem::new("turn_on_blocked")
        .with_goal("on")
        .with_constraint("occurs(flip, T)") // encoded as `:- occurs(flip, T).`
        .with_max_steps(3);
    let r3 = solver.solve(&domain, &unsat).await?;
    println!("[unsat] success={} (expect false)", r3.is_success());
    assert!(
        !r3.is_success(),
        "expected UNSAT when flipping is forbidden"
    );

    // (4) Conflict extraction localizes the cause.
    let conflict = solver.explain_unsat(&domain, &unsat).await?;
    println!("[conflict] label={}", conflict.label());
    println!("--- repair prompt ---\n{}", conflict.to_repair_prompt());

    // (5) UNSAT via unreachable goal (no flip needed, but goal references nothing achievable).
    let unreachable = PlanningProblem::new("impossible")
        .with_goal("powered") // 'powered' is never produced by any action
        .with_max_steps(3);
    let r5 = solver.solve(&domain, &unreachable).await?;
    if !r5.is_success() {
        let c = solver.explain_unsat(&domain, &unreachable).await?;
        println!("[conflict2] label={}", c.label());
    }

    // (6) Independent plan validation: a correct plan validates, a wrong one doesn't.
    let good = vec![PlanStep::new("flip", 0)];
    let vr = solver.validate_plan(&domain, &sat, &good).await?;
    println!(
        "[validate good] valid={} exec={} goals={} ({})",
        vr.valid, vr.executable, vr.goals_achieved, vr.detail
    );
    assert!(vr.valid, "expected the flip plan to be valid");

    let empty: Vec<PlanStep> = vec![]; // doing nothing never turns the switch on
    let vr2 = solver.validate_plan(&domain, &sat, &empty).await?;
    println!("[validate empty] valid={} ({})", vr2.valid, vr2.detail);
    assert!(
        !vr2.valid,
        "expected the empty plan to be invalid for goal 'on'"
    );

    println!("OK");
    Ok(())
}
