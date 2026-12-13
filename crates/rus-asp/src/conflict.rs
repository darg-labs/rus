//! Conflict (unsat-core) extraction for UNSAT planning problems.
//!
//! When the solver returns UNSAT, the *reason* is the high-value repair signal.
//! Generic LLM-as-formalizer pipelines re-prompt with "the solver failed, try
//! again", which is uninformative. Instead we localize the conflict:
//!
//! - **Constraint conflict** — a *minimal unsatisfiable subset* (MUS) of the
//!   hard constraints, found by the standard deletion-based algorithm
//!   (O(#hard) solver calls). Relaxing/fixing any of these can restore SAT.
//! - **Unreachable goals** — goals that cannot be achieved even with all hard
//!   constraints dropped (usually a grounding or initial-state error).
//! - **Conflicting goals** — each goal is individually achievable but they
//!   cannot all hold together.
//! - **Horizon too small** — a solution exists at a larger step bound.
//!
//! The resulting [`ConflictExplanation::to_repair_prompt`] is fed back to the
//! LLM so it repairs the *encoding*, not just retries blindly.

use crate::domain::Domain;
use crate::problem::{Goal, PlanningProblem};
use crate::solver::AspSolver;
use crate::AspResult;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use tracing::{debug, info};

/// A localized explanation of why a problem is unsatisfiable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ConflictExplanation {
    /// A minimal set of hard constraints that jointly cause unsatisfiability.
    ConflictingConstraints {
        /// The conflicting hard-constraint expressions.
        expressions: Vec<String>,
    },
    /// Goals unreachable from the initial state even ignoring hard constraints.
    UnreachableGoals {
        /// The individually-unreachable goal predicates.
        goals: Vec<String>,
    },
    /// Each goal is individually reachable, but not jointly.
    ConflictingGoals {
        /// The required goal predicates that conflict as a set.
        goals: Vec<String>,
    },
    /// A solution exists at a larger horizon than was allowed.
    HorizonTooSmall {
        /// The horizon that was tried.
        tried: u32,
        /// A horizon at which a solution was found.
        suggested: u32,
    },
    /// The cause could not be localized.
    Unlocalized,
}

impl ConflictExplanation {
    /// A short machine label for metrics / failure taxonomy.
    pub fn label(&self) -> &'static str {
        match self {
            ConflictExplanation::ConflictingConstraints { .. } => "conflicting_constraints",
            ConflictExplanation::UnreachableGoals { .. } => "unreachable_goals",
            ConflictExplanation::ConflictingGoals { .. } => "conflicting_goals",
            ConflictExplanation::HorizonTooSmall { .. } => "horizon_too_small",
            ConflictExplanation::Unlocalized => "unlocalized",
        }
    }

    /// An LLM-readable description with a concrete repair instruction.
    pub fn to_repair_prompt(&self) -> String {
        match self {
            ConflictExplanation::ConflictingConstraints { expressions } => format!(
                "The solver proved UNSAT. These hard constraints form a minimal conflicting \
                 set — they cannot all be satisfied together with the goals:\n{}\n\
                 Fix the encoding: correct a mistaken constraint, drop one that should not be \
                 hard, or fix the facts/goals that make them conflict.",
                bullets(expressions)
            ),
            ConflictExplanation::UnreachableGoals { goals } => format!(
                "The solver proved UNSAT. These goals are unreachable from the initial state \
                 under the domain's actions, even ignoring all constraints:\n{}\n\
                 Fix the encoding: check that the initial state is complete and correctly \
                 grounded, and that each goal is expressed with the right fluent and arguments.",
                bullets(goals)
            ),
            ConflictExplanation::ConflictingGoals { goals } => format!(
                "The solver proved UNSAT. Each goal is individually achievable, but they cannot \
                 all hold at once — the goal set is contradictory:\n{}\n\
                 Fix the encoding: drop or weaken a conflicting goal, or mark some as soft.",
                bullets(goals)
            ),
            ConflictExplanation::HorizonTooSmall { tried, suggested } => format!(
                "The solver proved UNSAT at horizon {tried}, but a solution exists at horizon \
                 {suggested}. Increase max_steps to at least {suggested}."
            ),
            ConflictExplanation::Unlocalized => "The problem is unsatisfiable but the cause \
                could not be localized. Review the goals, initial state, and constraints for \
                grounding or logical errors."
                .to_string(),
        }
    }
}

fn bullets(items: &[String]) -> String {
    items
        .iter()
        .map(|s| format!("  - {}", s))
        .collect::<Vec<_>>()
        .join("\n")
}

impl AspSolver {
    /// Localize why `problem` is unsatisfiable against `domain`.
    ///
    /// Assumes the caller already observed UNSAT. Performs a bounded number of
    /// additional solver calls (deletion-based MUS over hard constraints, then
    /// goal/horizon diagnosis).
    pub async fn explain_unsat(
        &self,
        domain: &Domain,
        problem: &PlanningProblem,
    ) -> AspResult<ConflictExplanation> {
        let hard_idx: Vec<usize> = problem
            .constraints
            .iter()
            .enumerate()
            .filter(|(_, c)| c.hard)
            .map(|(i, _)| i)
            .collect();

        // Step 1: does dropping all hard constraints restore satisfiability?
        let no_hard = with_hard_subset(problem, &HashSet::new());
        let no_hard_sat = self.is_sat(domain, &no_hard).await?;

        if no_hard_sat && !hard_idx.is_empty() {
            // Conflict lies in the hard constraints → minimize to a MUS.
            info!("UNSAT localized to hard constraints; computing minimal core");
            let mus = self
                .minimal_constraint_core(domain, problem, &hard_idx)
                .await?;
            let expressions = mus
                .iter()
                .map(|&i| problem.constraints[i].expression.clone())
                .collect();
            return Ok(ConflictExplanation::ConflictingConstraints { expressions });
        }

        if no_hard_sat {
            // No hard constraints existed yet dropping them is SAT — shouldn't
            // happen if the caller saw UNSAT, but be safe.
            return Ok(ConflictExplanation::Unlocalized);
        }

        // Step 2: still UNSAT without hard constraints → goal or horizon issue.
        // Try a larger horizon first.
        let suggested = (problem.max_steps.saturating_mul(2)).max(problem.max_steps + 5);
        let mut bigger = no_hard.clone();
        bigger.max_steps = suggested;
        if self.is_sat(domain, &bigger).await? {
            return Ok(ConflictExplanation::HorizonTooSmall {
                tried: problem.max_steps,
                suggested,
            });
        }

        // Step 3: diagnose goals individually at the larger horizon.
        let required: Vec<&Goal> = problem.goals.iter().filter(|g| g.required).collect();
        let mut unreachable = Vec::new();
        for g in &required {
            let mut single = bigger.clone();
            single.goals = vec![(*g).clone()];
            if !self.is_sat(domain, &single).await? {
                unreachable.push(g.predicate.clone());
            }
        }

        if !unreachable.is_empty() {
            return Ok(ConflictExplanation::UnreachableGoals { goals: unreachable });
        }

        // All individually reachable but jointly UNSAT → conflicting goals.
        if required.len() > 1 {
            return Ok(ConflictExplanation::ConflictingGoals {
                goals: required.iter().map(|g| g.predicate.clone()).collect(),
            });
        }

        Ok(ConflictExplanation::Unlocalized)
    }

    /// Deletion-based minimal unsatisfiable subset over the given hard-constraint
    /// indices. Precondition: with all of `hard_idx` present the problem is UNSAT,
    /// and with none present it is SAT.
    async fn minimal_constraint_core(
        &self,
        domain: &Domain,
        problem: &PlanningProblem,
        hard_idx: &[usize],
    ) -> AspResult<Vec<usize>> {
        let mut current: HashSet<usize> = hard_idx.iter().copied().collect();
        for &i in hard_idx {
            if !current.contains(&i) {
                continue;
            }
            let mut candidate = current.clone();
            candidate.remove(&i);
            let p = with_hard_subset(problem, &candidate);
            // If still UNSAT without constraint i, then i is not needed for the conflict.
            if !self.is_sat(domain, &p).await? {
                debug!(dropped = i, "constraint not part of core");
                current = candidate;
            }
        }
        let mut core: Vec<usize> = current.into_iter().collect();
        core.sort_unstable();
        Ok(core)
    }

    /// Convenience: solve and report only satisfiability.
    async fn is_sat(&self, domain: &Domain, problem: &PlanningProblem) -> AspResult<bool> {
        Ok(self.solve(domain, problem).await?.is_success())
    }
}

/// Clone `problem`, keeping all soft constraints and only the hard constraints
/// whose original index is in `keep`.
fn with_hard_subset(problem: &PlanningProblem, keep: &HashSet<usize>) -> PlanningProblem {
    let mut p = problem.clone();
    p.constraints = problem
        .constraints
        .iter()
        .enumerate()
        .filter(|(i, c)| !c.hard || keep.contains(i))
        .map(|(_, c)| c.clone())
        .collect();
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_repair_prompt_constraints() {
        let e = ConflictExplanation::ConflictingConstraints {
            expressions: vec![":- occurs(a,T).".into(), ":- occurs(b,T).".into()],
        };
        let p = e.to_repair_prompt();
        assert!(p.contains("minimal conflicting set"));
        assert!(p.contains("occurs(a,T)"));
        assert_eq!(e.label(), "conflicting_constraints");
    }

    #[test]
    fn test_with_hard_subset_keeps_soft_drops_unkept_hard() {
        use crate::problem::PlanConstraint;
        let mut problem = PlanningProblem::new("t").with_goal("done");
        problem.constraints = vec![
            PlanConstraint::hard(":- a."),    // idx 0
            PlanConstraint::soft(":- b.", 5), // idx 1
            PlanConstraint::hard(":- c."),    // idx 2
        ];
        let keep: HashSet<usize> = [2usize].into_iter().collect();
        let p = with_hard_subset(&problem, &keep);
        // soft (b) kept + hard idx 2 (c) kept; hard idx 0 (a) dropped
        let exprs: Vec<&str> = p
            .constraints
            .iter()
            .map(|c| c.expression.as_str())
            .collect();
        assert_eq!(exprs, vec![":- b.", ":- c."]);
    }

    #[test]
    fn test_horizon_and_goal_prompts() {
        assert!(ConflictExplanation::HorizonTooSmall {
            tried: 5,
            suggested: 10
        }
        .to_repair_prompt()
        .contains("horizon 10"));
        assert!(ConflictExplanation::UnreachableGoals {
            goals: vec!["on(a,b)".into()]
        }
        .to_repair_prompt()
        .contains("unreachable"));
    }
}
