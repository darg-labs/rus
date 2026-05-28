//! Benchmark tasks. Each task pairs a natural-language goal with a hand-authored
//! **gold** planning problem (the ground truth). All baselines are scored by
//! validating their produced plan against this gold problem, so the LLM-direct
//! baseline (which never synthesizes a problem) is judged on the same yardstick.

use rus_asp::PlanningProblem;

/// One benchmark task.
pub struct BenchTask {
    /// Stable task id.
    pub id: String,
    /// Domain name (see [`crate::domains`]).
    pub domain: String,
    /// Natural-language goal given to the planners.
    pub nl_goal: String,
    /// Optional extra context.
    pub context: Option<String>,
    /// Ground-truth problem used for scoring (goals, initial state, objects,
    /// hard constraints).
    pub gold: PlanningProblem,
    /// Whether this task carries a hard constraint (the expressive regime).
    pub constrained: bool,
}

fn p(id: &str) -> PlanningProblem {
    PlanningProblem::new(id).with_max_steps(25)
}

/// Standard 3-block start state: all on the table, all clear, hand empty.
fn three_on_table(mut prob: PlanningProblem) -> PlanningProblem {
    prob = prob.with_objects("block", vec!["a".into(), "b".into(), "c".into()]);
    for b in ["a", "b", "c"] {
        prob = prob.with_initial_state(format!("ontable({b})"));
        prob = prob.with_initial_state(format!("clear({b})"));
    }
    prob.with_initial_state("handempty")
}

/// Blocks-world tasks of increasing difficulty, including a constrained variant.
pub fn blocksworld_tasks() -> Vec<BenchTask> {
    vec![
        BenchTask {
            id: "bw_tower_abc".into(),
            domain: "blocksworld".into(),
            nl_goal: "Blocks a, b and c all start on the table. Build a single tower with a on \
                      top of b, and b on top of c."
                .into(),
            context: None,
            gold: three_on_table(p("bw_tower_abc"))
                .with_goal("on(a,b)")
                .with_goal("on(b,c)"),
            constrained: false,
        },
        BenchTask {
            id: "bw_pair".into(),
            domain: "blocksworld".into(),
            nl_goal: "Blocks a, b and c are all on the table. Put block b on top of block c."
                .into(),
            context: None,
            gold: three_on_table(p("bw_pair")).with_goal("on(b,c)"),
            constrained: false,
        },
        BenchTask {
            id: "bw_invert".into(),
            domain: "blocksworld".into(),
            nl_goal: "There is a tower with a on b, and b on c (c is on the table). Rearrange the \
                      blocks into the opposite tower: c on b, and b on a."
                .into(),
            context: None,
            gold: PlanningProblem::new("bw_invert")
                .with_max_steps(25)
                .with_objects("block", vec!["a".into(), "b".into(), "c".into()])
                .with_initial_state("on(a,b)")
                .with_initial_state("on(b,c)")
                .with_initial_state("ontable(c)")
                .with_initial_state("clear(a)")
                .with_initial_state("handempty")
                .with_goal("on(c,b)")
                .with_goal("on(b,a)"),
            constrained: false,
        },
        BenchTask {
            id: "bw_reverse5".into(),
            domain: "blocksworld".into(),
            nl_goal: "There is a five-block tower: a on b, b on c, c on d, d on e, with e on the \
                      table. Completely reverse it into the tower e on d on c on b on a, with a \
                      on the table."
                .into(),
            context: None,
            gold: PlanningProblem::new("bw_reverse5")
                .with_max_steps(40)
                .with_objects(
                    "block",
                    vec!["a".into(), "b".into(), "c".into(), "d".into(), "e".into()],
                )
                .with_initial_state("on(a,b)")
                .with_initial_state("on(b,c)")
                .with_initial_state("on(c,d)")
                .with_initial_state("on(d,e)")
                .with_initial_state("ontable(e)")
                .with_initial_state("clear(a)")
                .with_initial_state("handempty")
                .with_goal("on(e,d)")
                .with_goal("on(d,c)")
                .with_goal("on(c,b)")
                .with_goal("on(b,a)")
                .with_goal("ontable(a)"),
            constrained: false,
        },
        BenchTask {
            id: "bw_tower_no_hold_c".into(),
            domain: "blocksworld".into(),
            nl_goal: "Blocks a, b and c start on the table. Build the tower a on b on c. \
                      Important safety rule: the arm must NEVER hold or move block c — it stays on \
                      the table the whole time."
                .into(),
            context: None,
            // Same tower goal, but with a hard constraint forbidding ever holding c.
            gold: three_on_table(p("bw_tower_no_hold_c"))
                .with_goal("on(a,b)")
                .with_goal("on(b,c)")
                .with_constraint("holds(holding(c), T)"),
            constrained: true,
        },
    ]
}

/// Standard warehouse start: robots r1,r2 free at the depot; packages at the depot.
fn warehouse_init(mut prob: PlanningProblem, packages: &[&str]) -> PlanningProblem {
    prob = prob
        .with_objects("robot", vec!["r1".into(), "r2".into()])
        .with_objects("location", vec!["depot".into(), "a".into(), "b".into()])
        .with_objects(
            "package",
            packages.iter().map(|s| s.to_string()).collect(),
        );
    for r in ["r1", "r2"] {
        prob = prob.with_initial_state(format!("at({r},depot)"));
        prob = prob.with_initial_state(format!("free({r})"));
    }
    for pkg in packages {
        prob = prob.with_initial_state(format!("pkgat({pkg},depot)"));
    }
    prob
}

/// Multi-robot warehouse tasks, including expressive-constraint variants.
pub fn warehouse_tasks() -> Vec<BenchTask> {
    vec![
        BenchTask {
            id: "wh_deliver_one".into(),
            domain: "warehouse".into(),
            nl_goal: "Two robots r1 and r2 start at the depot. Package p1 is at the depot. \
                      Deliver package p1 to location b."
                .into(),
            context: None,
            gold: warehouse_init(p("wh_deliver_one"), &["p1"]).with_goal("pkgat(p1,b)"),
            constrained: false,
        },
        BenchTask {
            id: "wh_deliver_two".into(),
            domain: "warehouse".into(),
            nl_goal: "Robots r1 and r2 are at the depot, where packages p1 and p2 also start. \
                      Deliver p1 to location a and p2 to location b."
                .into(),
            context: None,
            gold: warehouse_init(p("wh_deliver_two"), &["p1", "p2"])
                .with_goal("pkgat(p1,a)")
                .with_goal("pkgat(p2,b)"),
            constrained: false,
        },
        BenchTask {
            id: "wh_keep_free".into(),
            domain: "warehouse".into(),
            nl_goal: "Robots r1 and r2 start at the depot with package p1. Deliver p1 to \
                      location a. Important: keep robot r2 free for rush jobs — r2 must never \
                      carry any package."
                .into(),
            context: None,
            gold: warehouse_init(p("wh_keep_free"), &["p1"])
                .with_goal("pkgat(p1,a)")
                .with_constraint("holds(carrying(r2,P), T)"),
            constrained: true,
        },
        BenchTask {
            id: "wh_blocked_aisle".into(),
            domain: "warehouse".into(),
            nl_goal: "Robots r1 and r2 start at the depot with package p1. Deliver p1 to \
                      location b. Safety rule: robot r1 must NEVER enter location a (that aisle \
                      is blocked for r1)."
                .into(),
            context: None,
            gold: warehouse_init(p("wh_blocked_aisle"), &["p1"])
                .with_goal("pkgat(p1,b)")
                .with_constraint("holds(at(r1,a), T)"),
            constrained: true,
        },
    ]
}

/// Warehouse start with 4 locations (depot,a,b,c) and the given packages.
fn warehouse4(mut prob: PlanningProblem, packages: &[&str]) -> PlanningProblem {
    prob = prob
        .with_objects("robot", vec!["r1".into(), "r2".into()])
        .with_objects(
            "location",
            vec!["depot".into(), "a".into(), "b".into(), "c".into()],
        )
        .with_objects("package", packages.iter().map(|s| s.to_string()).collect());
    for r in ["r1", "r2"] {
        prob = prob.with_initial_state(format!("at({r},depot)"));
        prob = prob.with_initial_state(format!("free({r})"));
    }
    for pkg in packages {
        prob = prob.with_initial_state(format!("pkgat({pkg},depot)"));
    }
    prob
}

/// Harder warehouse tasks: 3 packages, 2 robots (capacity 1) — scheduling is
/// non-trivial, and the constrained variant forces long sequential planning.
pub fn warehouse_hard_tasks() -> Vec<BenchTask> {
    vec![
        BenchTask {
            id: "wh_busy".into(),
            domain: "warehouse".into(),
            nl_goal: "Robots r1 and r2 start at the depot, where packages p1, p2 and p3 also \
                      start. Deliver p1 to location a, p2 to location b, and p3 to location c."
                .into(),
            context: None,
            gold: warehouse4(p("wh_busy").with_max_steps(20), &["p1", "p2", "p3"])
                .with_goal("pkgat(p1,a)")
                .with_goal("pkgat(p2,b)")
                .with_goal("pkgat(p3,c)"),
            constrained: false,
        },
        BenchTask {
            id: "wh_busy_free".into(),
            domain: "warehouse".into(),
            nl_goal: "Robots r1 and r2 start at the depot with packages p1, p2 and p3. Deliver \
                      p1 to a, p2 to b, and p3 to c. Critical: keep robot r2 completely free — \
                      it must never carry any package (so r1 must handle every delivery)."
                .into(),
            context: None,
            gold: warehouse4(p("wh_busy_free").with_max_steps(25), &["p1", "p2", "p3"])
                .with_goal("pkgat(p1,a)")
                .with_goal("pkgat(p2,b)")
                .with_goal("pkgat(p3,c)")
                .with_constraint("holds(carrying(r2,P), T)"),
            constrained: true,
        },
    ]
}

/// "Close-but-wrong synthesis" task set: ambiguous NL, near-miss vocabulary,
/// and implicit constraints. Designed to stress the *synthesis* step — the
/// regime where GROUND's domain-checked grounding and unsat-core repair should
/// rescue cases that a generic "UNSAT, retry" baseline cannot. Tasks use the
/// existing blocksworld and warehouse domains; gold problems encode the
/// intended interpretation, so any task whose validity gap between B3 and B4
/// is large is, by definition, a close-but-wrong-synthesis win.
pub fn close_but_wrong_tasks() -> Vec<BenchTask> {
    vec![
        // (1) Near-miss vocabulary — "bricks" instead of the domain's "block".
        // A weak model may invent a `brick/1` predicate; B4 catches the
        // unknown fluent at the grounding step.
        BenchTask {
            id: "cbw_brick_tower".into(),
            domain: "blocksworld".into(),
            nl_goal: "Three bricks called a, b and c are sitting on the table. Stack them so \
                      brick a is on brick b, and brick b is on brick c."
                .into(),
            context: None,
            gold: three_on_table(p("cbw_brick_tower"))
                .with_goal("on(a,b)")
                .with_goal("on(b,c)"),
            constrained: false,
        },
        // (2) Implicit "don't touch" — easily silently dropped at synthesis.
        // Gold encodes the constraint; B0/B3 may omit it.
        BenchTask {
            id: "cbw_dont_touch_c".into(),
            domain: "blocksworld".into(),
            nl_goal: "Blocks a, b and c are all on the table. Build a tower with a on top of b. \
                      Please do not touch block c — leave it exactly where it is."
                .into(),
            context: None,
            gold: three_on_table(p("cbw_dont_touch_c"))
                .with_goal("on(a,b)")
                // c never picked up, never moved
                .with_constraint("holds(holding(c), T)"),
            constrained: true,
        },
        // (3) Ambiguous order: "stack a, b, c into a tower" leaves order open.
        // Gold picks the lexicographic top->bottom order a-on-b-on-c.
        BenchTask {
            id: "cbw_ambiguous_order".into(),
            domain: "blocksworld".into(),
            nl_goal: "Stack a, b and c into a single tower (top-down order: a, b, c). \
                      They all start on the table."
                .into(),
            context: None,
            gold: three_on_table(p("cbw_ambiguous_order"))
                .with_goal("on(a,b)")
                .with_goal("on(b,c)"),
            constrained: false,
        },
        // (4) Synonym predicate — "parcel" for "package".
        BenchTask {
            id: "cbw_parcel_to_b".into(),
            domain: "warehouse".into(),
            nl_goal: "Two robots r1 and r2 start at the depot. There is one parcel called p1 at \
                      the depot. Get the parcel to location b."
                .into(),
            context: None,
            gold: warehouse_init(p("cbw_parcel_to_b"), &["p1"]).with_goal("pkgat(p1,b)"),
            constrained: false,
        },
        // (5) Soft preference that should NOT become a hard constraint.
        // A naive synthesis may over-encode "if you can" as a denial; B4 may
        // also do so, but the gold has NO hard constraint — so the metric is
        // whether the plan is valid against the unconstrained gold problem.
        BenchTask {
            id: "cbw_soft_preference".into(),
            domain: "warehouse".into(),
            nl_goal: "Robots r1 and r2 start at the depot with package p1. Deliver p1 to \
                      location a. If you can, prefer using robot r2 — but either robot is fine."
                .into(),
            context: None,
            gold: warehouse_init(p("cbw_soft_preference"), &["p1"]).with_goal("pkgat(p1,a)"),
            constrained: false,
        },
        // (6) Negative phrasing — "without entering a" — easily mis-formalized
        // as `not at(_,a)` (wrong type) or dropped silently.
        BenchTask {
            id: "cbw_without_entering_a".into(),
            domain: "warehouse".into(),
            nl_goal: "Robots r1 and r2 start at the depot with package p1. Deliver p1 to \
                      location b without ever sending robot r1 into location a."
                .into(),
            context: None,
            gold: warehouse_init(p("cbw_without_entering_a"), &["p1"])
                .with_goal("pkgat(p1,b)")
                .with_constraint("holds(at(r1,a), T)"),
            constrained: true,
        },
    ]
}

/// All benchmark tasks.
pub fn all_tasks() -> Vec<BenchTask> {
    let mut v = blocksworld_tasks();
    v.extend(warehouse_tasks());
    v.extend(warehouse_hard_tasks());
    v.extend(close_but_wrong_tasks());
    v
}

/// Tasks for a specific domain.
pub fn tasks_for_domain(domain: &str) -> Vec<BenchTask> {
    all_tasks().into_iter().filter(|t| t.domain == domain).collect()
}
