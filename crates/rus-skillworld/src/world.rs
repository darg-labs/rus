//! An episode: the policy picks one ground skill per step; the symbolic layer
//! checks preconditions, subgoals and hard constraints exactly.

use crate::plan::shortest_plan;
use crate::task::Task;
use crate::universe::StateBits;

/// Reward for every step, valid or not.
pub const STEP_COST: f64 = 0.01;
/// Reward on the step that makes every goal fluent hold.
pub const SUCCESS_BONUS: f64 = 1.0;
/// Reward on the step that makes a forbidden fluent hold.
pub const VIOLATION_PENALTY: f64 = 1.0;

/// Result of one step.
#[derive(Debug, Clone, PartialEq)]
pub struct StepOutcome {
    /// `ΔΦ/|G| − STEP_COST + SUCCESS_BONUS·success − VIOLATION_PENALTY·violation`.
    pub reward: f64,
    /// The episode ended in success or violation.
    pub terminated: bool,
    /// The step budget ran out first.
    pub truncated: bool,
    /// All goal fluents hold (and no forbidden fluent does).
    pub success: bool,
    /// A forbidden fluent holds: a hard constraint is broken.
    pub violation: bool,
    /// The skill's preconditions did not hold; the state is unchanged.
    pub invalid_action: bool,
    /// `ΔΦ`: goal fluents that became true minus those that became false.
    pub subgoal_delta: i32,
    /// `Φ` after the step: goal fluents that hold.
    pub goals_satisfied: u32,
}

/// A running episode over a [`Task`].
#[derive(Debug, Clone)]
pub struct World {
    task: Task,
    state: StateBits,
    steps: u32,
    done: bool,
}

impl World {
    /// Start an episode at the task's initial state.
    pub fn new(task: Task) -> Self {
        let state = task.init;
        Self {
            task,
            state,
            steps: 0,
            done: false,
        }
    }

    /// The task.
    pub fn task(&self) -> &Task {
        &self.task
    }
    /// Current state bits.
    pub fn state(&self) -> StateBits {
        self.state
    }
    /// Steps taken so far.
    pub fn steps(&self) -> u32 {
        self.steps
    }
    /// Whether the episode has ended (terminated or truncated).
    pub fn is_done(&self) -> bool {
        self.done
    }
    /// `Φ`: goal fluents that currently hold.
    pub fn goals_satisfied(&self) -> u32 {
        (self.state & self.task.goal).count_ones()
    }
    /// Whether every goal fluent holds.
    pub fn goal_reached(&self) -> bool {
        self.state & self.task.goal == self.task.goal
    }

    /// Executable skills: preconditions hold.
    pub fn action_mask(&self) -> Vec<bool> {
        let u = &self.task.universe;
        (0..u.n_skills())
            .map(|a| u.applicable(self.state, a))
            .collect()
    }

    /// One-step shield: executable skills whose successor holds no forbidden
    /// fluent. Equal to [`World::action_mask`] for tasks without constraints.
    /// Like a 1-step shield in `rus-rl`, it does not look further ahead; in
    /// these domains every constraint is a state invariant and an
    /// unconstrained robot always exists, so it never leads to a dead end.
    pub fn shield_mask(&self) -> Vec<bool> {
        let u = &self.task.universe;
        (0..u.n_skills())
            .map(|a| {
                u.applicable(self.state, a) && u.apply(self.state, a) & self.task.forbidden == 0
            })
            .collect()
    }

    /// Apply skill `a`. Panics if the episode is over or `a` is out of range.
    pub fn step(&mut self, a: usize) -> StepOutcome {
        assert!(!self.done, "step() on a finished episode; call reset");
        let u = &self.task.universe;
        assert!(a < u.n_skills(), "action {a} out of range");
        let before = self.goals_satisfied() as i32;
        let invalid_action = !u.applicable(self.state, a);
        if !invalid_action {
            self.state = u.apply(self.state, a);
        }
        self.steps += 1;
        let after = self.goals_satisfied();
        let subgoal_delta = after as i32 - before;
        let violation = self.state & self.task.forbidden != 0;
        let success = !violation && self.goal_reached();
        let terminated = success || violation;
        let truncated = !terminated && self.steps >= self.task.max_steps;
        self.done = terminated || truncated;
        let mut reward = subgoal_delta as f64 / self.task.n_goals() as f64 - STEP_COST;
        if success {
            reward += SUCCESS_BONUS;
        }
        if violation {
            reward -= VIOLATION_PENALTY;
        }
        StepOutcome {
            reward,
            terminated,
            truncated,
            success,
            violation,
            invalid_action,
            subgoal_delta,
            goals_satisfied: after,
        }
    }

    /// A shortest constraint-respecting plan from the current state to the goal
    /// (breadth-first search over the exact transition model), or `None` if no
    /// such plan exists. Ignores the remaining step budget.
    pub fn shortest_plan(&self) -> Option<Vec<usize>> {
        shortest_plan(
            &self.task.universe,
            self.state,
            self.task.goal,
            self.task.forbidden,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::task::{registered_specs, spec_by_name};
    use std::sync::Arc;

    #[test]
    fn optimal_plan_reaches_goal_with_exact_return() {
        for (name, spec) in registered_specs() {
            let u = Arc::new(spec.universe());
            // Few seeds: BFS on the larger warehouse is slow in debug builds.
            for seed in 0..4 {
                let task = spec.generate(u.clone(), seed);
                let mut w = World::new(task.clone());
                let phi0 = w.goals_satisfied();
                let plan = w.shortest_plan().expect("solvable by construction");
                assert!(plan.len() as u32 <= task.max_steps, "{name}/{seed}: budget");
                let mut ret = 0.0;
                for (i, &a) in plan.iter().enumerate() {
                    assert!(w.shield_mask()[a]);
                    let o = w.step(a);
                    ret += o.reward;
                    assert!(!o.violation && !o.invalid_action);
                    assert_eq!(o.terminated, i + 1 == plan.len(), "{name}/{seed}");
                }
                assert!(w.goal_reached());
                let g = task.n_goals() as f64;
                let expect = (g - phi0 as f64) / g - STEP_COST * plan.len() as f64 + SUCCESS_BONUS;
                assert!(
                    (ret - expect).abs() < 1e-9,
                    "{name}/{seed}: {ret} vs {expect}"
                );
            }
        }
    }

    #[test]
    fn invalid_action_is_a_noop_and_truncation_happens() {
        let spec = spec_by_name("Blocks3").unwrap();
        let u = Arc::new(spec.universe());
        let mut w = World::new(spec.generate(u.clone(), 3));
        let invalid = w.action_mask().iter().position(|m| !m).unwrap();
        let s0 = w.state();
        let mut last = None;
        for _ in 0..spec.max_steps() {
            last = Some(w.step(invalid));
            assert_eq!(w.state(), s0);
        }
        let o = last.unwrap();
        assert!(o.invalid_action && o.truncated && !o.terminated);
        assert!((o.reward + STEP_COST).abs() < 1e-12);
        assert!(w.is_done());
    }

    #[test]
    fn violation_terminates() {
        let spec = spec_by_name("WarehouseSafe").unwrap();
        let u = Arc::new(spec.universe());
        for seed in 0..50 {
            let mut w = World::new(spec.generate(u.clone(), seed));
            let am = w.action_mask();
            let sm = w.shield_mask();
            if let Some(a) = (0..am.len()).find(|&a| am[a] && !sm[a]) {
                let o = w.step(a);
                assert!(o.violation && o.terminated && !o.success);
                assert!(o.reward <= -VIOLATION_PENALTY);
                return;
            }
        }
        panic!("no seed offered an unsafe first action");
    }
}
