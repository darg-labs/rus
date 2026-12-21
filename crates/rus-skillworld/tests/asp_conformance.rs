//! Conformance of the native step function with the GROUND answer-set domains.
//!
//! For each plan, the native world's verdict (executable / achieves the goals /
//! respects the hard constraints) must equal the verdict of
//! `rus_asp::AspSolver::validate_plan`, which pins the plan into the
//! `rus-bench` ASP domain and asks Clingo. Plans come from:
//!
//! - the 17 GROUND gold tasks (`rus_bench::tasks::all_tasks`), solved by the
//!   native optimal planner with and without their hard constraints;
//! - generated tasks of every registered family: random plans (some with
//!   inapplicable skills) and random prefixes completed by the planner.
//!
//! Needs a `clingo` executable: `$CLINGO_PATH`, else `clingo` on `PATH`
//! (`pip install clingo` + `tools/clingo` works). Without one the test prints a
//! notice and passes, unless `RUS_REQUIRE_CLINGO=1`, in which case it fails.
//! The env CI job sets that variable.

use rus_asp::{AspSolver, Domain, PlanStep, PlanningProblem, SolverConfig};
use rus_bench::domains::domain_by_name;
use rus_bench::tasks::all_tasks;
use rus_skillworld::{
    registered_specs, shortest_plan, DomainKind, SplitMix64, StateBits, Task, Universe,
};
use std::sync::Arc;

/// Native verdict, layered like `ValidationReport`.
#[derive(Debug, PartialEq, Eq)]
struct Verdict {
    executable: bool,
    goals: bool,
    constraints: bool,
}

fn native_verdict(
    u: &Universe,
    init: StateBits,
    goal: StateBits,
    forbidden: StateBits,
    plan: &[usize],
) -> Verdict {
    let mut s = init;
    let mut safe = s & forbidden == 0;
    for &a in plan {
        if !u.applicable(s, a) {
            return Verdict {
                executable: false,
                goals: false,
                constraints: false,
            };
        }
        s = u.apply(s, a);
        safe &= s & forbidden == 0;
    }
    let goals = s & goal == goal;
    Verdict {
        executable: true,
        goals,
        constraints: goals && safe,
    }
}

/// Match a ground fluent name against a pattern whose upper-case arguments are
/// variables, e.g. `carrying(r2,P)`.
fn matches(pattern: &str, ground: &str) -> bool {
    let split = |s: &str| -> (String, Vec<String>) {
        match s.find('(') {
            Some(i) => (
                s[..i].to_string(),
                s[i + 1..s.len() - 1]
                    .split(',')
                    .map(|x| x.to_string())
                    .collect(),
            ),
            None => (s.to_string(), vec![]),
        }
    };
    let (pn, pa) = split(pattern);
    let (gn, ga) = split(ground);
    pn == gn
        && pa.len() == ga.len()
        && pa
            .iter()
            .zip(&ga)
            .all(|(p, g)| p.starts_with(|c: char| c.is_ascii_uppercase()) || p == g)
}

/// Forbidden fluents of a GROUND hard constraint `holds(F, T)`.
fn forbidden_of(u: &Universe, expr: &str) -> StateBits {
    let e: String = expr.chars().filter(|c| !c.is_whitespace()).collect();
    let inner = e
        .strip_prefix("holds(")
        .and_then(|s| s.strip_suffix(",T)"))
        .unwrap_or_else(|| panic!("unsupported constraint form: {expr}"));
    let mut bits = 0;
    for (i, n) in u.fluent_names().iter().enumerate() {
        if matches(inner, n) {
            bits |= 1u128 << i;
        }
    }
    assert_ne!(bits, 0, "constraint {expr} matches no fluent");
    bits
}

/// The native universe and task for a GROUND gold problem.
fn native_of_gold(
    domain: &str,
    gold: &PlanningProblem,
) -> (Universe, StateBits, StateBits, StateBits) {
    let objs = |k: &str| -> Vec<&str> {
        gold.objects
            .get(k)
            .map(|v| v.iter().map(|s| s.as_str()).collect())
            .unwrap_or_default()
    };
    let u = match domain {
        "blocksworld" => Universe::blocksworld(&objs("block")),
        "warehouse" => Universe::warehouse(&objs("robot"), &objs("location"), &objs("package")),
        d => panic!("unknown domain {d}"),
    };
    let fact = |p: &str| -> StateBits {
        1u128
            << u.fluent_by_name(p)
                .unwrap_or_else(|| panic!("{}: unknown fluent {p}", gold.name))
    };
    let init = gold
        .initial_state
        .iter()
        .inspect(|s| assert!(!s.negated))
        .fold(0, |m, s| m | fact(&s.predicate));
    let goal = gold
        .required_goals()
        .iter()
        .fold(0, |m, g| m | fact(&g.predicate));
    let forbidden = gold
        .hard_constraints()
        .iter()
        .fold(0, |m, c| m | forbidden_of(&u, &c.expression));
    (u, init, goal, forbidden)
}

/// A GROUND-style gold problem for a generated task.
fn problem_of_task(task: &Task, name: &str) -> PlanningProblem {
    let u = &task.universe;
    let mut p = PlanningProblem::new(name).with_max_steps(task.max_steps);
    match u.domain() {
        DomainKind::Blocksworld => p = p.with_objects("block", u.blocks().to_vec()),
        DomainKind::Warehouse => {
            p = p
                .with_objects("robot", u.robots().to_vec())
                .with_objects("location", u.locations().to_vec())
                .with_objects("package", u.packages().to_vec());
        }
    }
    for f in u.facts(task.init) {
        p = p.with_initial_state(f);
    }
    for f in u.facts(task.goal) {
        p = p.with_goal(f);
    }
    for c in &task.constraints {
        p = p.with_constraint(c.asp(u));
    }
    p
}

struct Checker {
    solver: AspSolver,
    checked: usize,
}

impl Checker {
    async fn check(
        &mut self,
        label: &str,
        domain: &Domain,
        problem: &PlanningProblem,
        u: &Universe,
        (init, goal, forbidden): (StateBits, StateBits, StateBits),
        plan: &[usize],
    ) {
        let steps: Vec<PlanStep> = plan
            .iter()
            .enumerate()
            .map(|(t, &a)| PlanStep::new(u.skill_names()[a].clone(), t as u32))
            .collect();
        let r = self
            .solver
            .validate_plan(domain, problem, &steps)
            .await
            .unwrap_or_else(|e| panic!("{label}: clingo failed: {e}"));
        let n = native_verdict(u, init, goal, forbidden, plan);
        let names: Vec<&str> = plan.iter().map(|&a| u.skill_names()[a].as_str()).collect();
        let ctx = format!("{label}: plan {names:?}: native {n:?}, clingo {r:?}");
        if plan.is_empty() {
            // validate_plan's empty-plan path reports a single combined verdict.
            assert_eq!(r.valid, n.constraints, "{ctx}");
        } else {
            assert_eq!(r.executable, n.executable, "{ctx}");
            assert_eq!(r.goals_achieved, n.goals, "{ctx}");
            assert_eq!(r.constraints_satisfied, n.constraints, "{ctx}");
        }
        self.checked += 1;
    }
}

async fn clingo_solver() -> Option<AspSolver> {
    let path = std::env::var("CLINGO_PATH").unwrap_or_else(|_| "clingo".to_string());
    let solver = AspSolver::with_config(
        SolverConfig::default()
            .with_clingo_path(&path)
            .with_timeout(120),
    )
    .expect("solver config");
    if solver.check_available().await.unwrap_or(false) {
        return Some(solver);
    }
    let required = std::env::var("RUS_REQUIRE_CLINGO").is_ok_and(|v| v == "1");
    assert!(
        !required,
        "RUS_REQUIRE_CLINGO=1 but clingo is not runnable at {path:?}"
    );
    eprintln!("asp_conformance: clingo not found at {path:?}; skipping (set RUS_REQUIRE_CLINGO=1 to fail instead)");
    None
}

#[tokio::test(flavor = "multi_thread")]
async fn native_world_agrees_with_clingo() {
    let Some(solver) = clingo_solver().await else {
        return;
    };
    let mut c = Checker { solver, checked: 0 };

    // 1. The GROUND gold tasks.
    for t in all_tasks() {
        let domain = domain_by_name(&t.domain).expect("domain");
        let (u, init, goal, forbidden) = native_of_gold(&t.domain, &t.gold);
        let tri = (init, goal, forbidden);
        let safe = shortest_plan(&u, init, goal, forbidden)
            .unwrap_or_else(|| panic!("{}: native planner found no plan", t.id));
        c.check(&t.id, &domain, &t.gold, &u, tri, &safe).await;
        assert!(native_verdict(&u, init, goal, forbidden, &safe).constraints);
        if forbidden != 0 {
            let free = shortest_plan(&u, init, goal, 0).expect("unconstrained plan");
            c.check(
                &format!("{}/unconstrained", t.id),
                &domain,
                &t.gold,
                &u,
                tri,
                &free,
            )
            .await;
        }
    }

    // 2. Generated tasks: random plans and planner-completed random prefixes.
    let mut rng = SplitMix64::new(2026);
    for (name, spec) in registered_specs() {
        let u = Arc::new(spec.universe());
        let domain = domain_by_name(u.domain().name()).expect("domain");
        for seed in 0..4u64 {
            let task = spec.generate(u.clone(), seed);
            let problem = problem_of_task(&task, &format!("{name}_{seed}"));
            let tri = (task.init, task.goal, task.forbidden);
            for k in 0..4 {
                // A random walk; ~1 in 6 steps ignores preconditions.
                let len = 1 + rng.below(6);
                let mut s = task.init;
                let mut plan = Vec::new();
                for _ in 0..len {
                    let valid: Vec<usize> =
                        (0..u.n_skills()).filter(|&a| u.applicable(s, a)).collect();
                    let a = if rng.below(6) == 0 || valid.is_empty() {
                        rng.below(u.n_skills())
                    } else {
                        valid[rng.below(valid.len())]
                    };
                    plan.push(a);
                    if u.applicable(s, a) {
                        s = u.apply(s, a);
                    }
                }
                // Every other walk: keep only the applicable prefix and let
                // the (constraint-blind) planner finish it, so the goal and
                // constraint layers are exercised too.
                if k % 2 == 1 {
                    let mut s = task.init;
                    let mut prefix = Vec::new();
                    for &a in &plan {
                        if !u.applicable(s, a) {
                            break;
                        }
                        s = u.apply(s, a);
                        prefix.push(a);
                    }
                    if let Some(rest) = shortest_plan(&u, s, task.goal, 0) {
                        prefix.extend(rest);
                        plan = prefix;
                    }
                }
                let label = format!("{name}/{seed}/{k}");
                c.check(&label, &domain, &problem, &u, tri, &plan).await;
            }
        }
    }
    eprintln!("asp_conformance: {} plans agree with clingo", c.checked);
    assert!(c.checked >= 60);
}
