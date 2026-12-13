//! Independent plan validation by pinning a plan into the ASP program.
//!
//! To compare *all* baselines fairly — including the LLM-direct planner that
//! never invokes the solver — we need a single yardstick that answers: does
//! this action sequence actually achieve the goals under the domain, without
//! violating any hard constraint?
//!
//! We validate by *pinning* the candidate plan: the domain's choice rule still
//! generates `occurs/2`, but we force `occurs` to equal exactly the plan's
//! steps. The program is then satisfiable iff the plan is executable
//! (preconditions hold), achieves the goals, and respects the constraints.
//! Running it in three layers (pin only → +goals → +constraints) localizes
//! *why* an invalid plan fails. This is domain-agnostic: it works for raw-ASP
//! expert domains, not just the structural encoder.

use crate::domain::Domain;
use crate::problem::PlanningProblem;
use crate::solver::AspSolver;
use crate::AspResult;
use serde::{Deserialize, Serialize};

/// One step of a candidate plan: an action term at a time step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanStep {
    /// The action term, e.g. `flip` or `move(r1, dock)`.
    pub action: String,
    /// The time step (0-based).
    pub time: u32,
}

impl PlanStep {
    /// Create a plan step.
    pub fn new(action: impl Into<String>, time: u32) -> Self {
        Self {
            action: action.into(),
            time,
        }
    }
}

/// Outcome of validating a plan against a domain + problem.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidationReport {
    /// Every action's preconditions held when it executed.
    pub executable: bool,
    /// All required goals hold at the horizon (given executability).
    pub goals_achieved: bool,
    /// All hard constraints are respected (given goals).
    pub constraints_satisfied: bool,
    /// The plan is fully valid: executable ∧ goals ∧ constraints.
    pub valid: bool,
    /// Number of steps in the validated plan.
    pub plan_len: usize,
    /// Human-readable summary of the first failing layer.
    pub detail: String,
}

impl ValidationReport {
    fn invalid_empty() -> Self {
        Self {
            executable: false,
            goals_achieved: false,
            constraints_satisfied: false,
            valid: false,
            plan_len: 0,
            detail: "empty plan".to_string(),
        }
    }
}

impl AspSolver {
    /// Validate a candidate plan independently of how it was produced.
    pub async fn validate_plan(
        &self,
        domain: &Domain,
        problem: &PlanningProblem,
        plan: &[PlanStep],
    ) -> AspResult<ValidationReport> {
        if plan.is_empty() {
            // An empty plan is only valid if the goals already hold initially;
            // check that via the goal layer with no actions pinned.
            let prog = build_validation_program(domain, problem, plan, true, true);
            let ok = self.solve_program(&prog).await?.is_success();
            let mut r = ValidationReport::invalid_empty();
            if ok {
                r.executable = true;
                r.goals_achieved = true;
                r.constraints_satisfied = true;
                r.valid = true;
                r.detail = "empty plan; goals already satisfied".to_string();
            }
            return Ok(r);
        }

        // Layer 1: executability (pin plan, ignore goals & constraints).
        let exec_prog = build_validation_program(domain, problem, plan, false, false);
        let executable = self.solve_program(&exec_prog).await?.is_success();

        // Layer 2: goal achievement (pin plan + goals).
        let goals_achieved = if executable {
            let prog = build_validation_program(domain, problem, plan, true, false);
            self.solve_program(&prog).await?.is_success()
        } else {
            false
        };

        // Layer 3: constraint satisfaction (pin plan + goals + constraints).
        let constraints_satisfied = if goals_achieved {
            let prog = build_validation_program(domain, problem, plan, true, true);
            self.solve_program(&prog).await?.is_success()
        } else {
            false
        };

        let valid = executable && goals_achieved && constraints_satisfied;
        let detail = if !executable {
            "plan is not executable: an action's preconditions are violated".to_string()
        } else if !goals_achieved {
            "plan executes but does not achieve all required goals".to_string()
        } else if !constraints_satisfied {
            "plan achieves goals but violates a hard constraint".to_string()
        } else {
            "valid".to_string()
        };

        Ok(ValidationReport {
            executable,
            goals_achieved,
            constraints_satisfied,
            valid,
            plan_len: plan.len(),
            detail,
        })
    }
}

/// Build a validation program that pins `occurs` to exactly the plan.
fn build_validation_program(
    domain: &Domain,
    problem: &PlanningProblem,
    plan: &[PlanStep],
    include_goals: bool,
    include_constraints: bool,
) -> String {
    let mut parts: Vec<String> = Vec::new();

    // Horizon must cover the plan; use max(problem horizon, last step + 1).
    let plan_horizon = plan.iter().map(|s| s.time + 1).max().unwrap_or(0);
    let horizon = problem.max_steps.max(plan_horizon).max(1);
    parts.push(format!("#const horizon = {}.", horizon));

    // Domain (time, inertia, effects, preconditions-as-constraints, choice rule,
    // domain-level constraints, raw ASP).
    parts.push(domain.to_asp());

    // Problem objects.
    for (type_name, objects) in &problem.objects {
        for obj in objects {
            parts.push(format!("{}({}).", type_name, obj));
        }
    }

    // Initial state.
    for state in &problem.initial_state {
        if state.negated {
            parts.push(format!("-holds({}, 0).", state.predicate));
        } else {
            parts.push(format!("holds({}, 0).", state.predicate));
        }
    }

    // Pin the plan: occurs must equal exactly the planned steps.
    parts.push("% Pinned plan".to_string());
    for step in plan {
        parts.push(format!("planstep({}, {}).", step.action, step.time));
    }
    parts.push(":- planstep(A, T), not occurs(A, T).".to_string());
    parts.push(":- occurs(A, T), not planstep(A, T).".to_string());

    // Goals (required only — these are the hard success criteria).
    if include_goals {
        for goal in problem.required_goals() {
            parts.push(format!(":- not holds({}, horizon).", goal.predicate));
        }
    }

    // Hard constraints.
    if include_constraints {
        for c in problem.hard_constraints() {
            parts.push(format!(":- {}.", c.expression));
        }
    }

    parts.push("#show occurs/2.".to_string());
    parts.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::Fluent;

    fn switch_domain() -> Domain {
        Domain::new("switch")
            .with_fluent(Fluent::new("on"))
            .with_raw_asp(
                r#"
action(flip).
holds(on, T+1) :- occurs(flip, T), not holds(on, T), time(T), T < horizon.
-holds(on, T+1) :- occurs(flip, T), holds(on, T), time(T), T < horizon.
:- occurs(A, T), occurs(B, T), A != B.
"#,
            )
    }

    #[test]
    fn test_build_program_pins_plan() {
        let d = switch_domain();
        let p = PlanningProblem::new("t").with_goal("on").with_max_steps(3);
        let plan = vec![PlanStep::new("flip", 0)];
        let prog = build_validation_program(&d, &p, &plan, true, true);
        assert!(prog.contains("planstep(flip, 0)."));
        assert!(prog.contains(":- planstep(A, T), not occurs(A, T)."));
        assert!(prog.contains(":- occurs(A, T), not planstep(A, T)."));
        assert!(prog.contains(":- not holds(on, horizon)."));
    }

    #[test]
    fn test_horizon_covers_plan() {
        let d = switch_domain();
        let p = PlanningProblem::new("t").with_goal("on").with_max_steps(2);
        let plan = vec![PlanStep::new("flip", 4)]; // beyond problem horizon
        let prog = build_validation_program(&d, &p, &plan, false, false);
        assert!(prog.contains("#const horizon = 5.")); // 4 + 1
    }
}
