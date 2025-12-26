//! Planning problem representation.
//!
//! A planning problem specifies what we want to achieve (goals),
//! where we start from (initial state), and any constraints that must hold.

use crate::error::{AspError, AspResult};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

/// Unique identifier for a planning problem.
pub type ProblemId = Uuid;

/// A goal condition that must be achieved.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Goal {
    /// The goal predicate in ASP format (e.g., "holding(cup)").
    pub predicate: String,

    /// Whether this goal is required (hard constraint) or preferred (soft).
    pub required: bool,

    /// Priority weight for soft goals (higher = more important).
    pub priority: u32,

    /// Human-readable description.
    pub description: Option<String>,
}

impl Goal {
    /// Create a required goal.
    pub fn required(predicate: impl Into<String>) -> Self {
        Self {
            predicate: predicate.into(),
            required: true,
            priority: 100,
            description: None,
        }
    }

    /// Create an optional (soft) goal.
    pub fn optional(predicate: impl Into<String>, priority: u32) -> Self {
        Self {
            predicate: predicate.into(),
            required: false,
            priority,
            description: None,
        }
    }

    /// Add a description.
    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }
}

/// A fact in the initial state.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InitialState {
    /// The state predicate in ASP format (e.g., "at(robot, kitchen)").
    pub predicate: String,

    /// Whether this fact is negated.
    pub negated: bool,
}

impl InitialState {
    /// Create a positive initial state fact.
    pub fn fact(predicate: impl Into<String>) -> Self {
        Self {
            predicate: predicate.into(),
            negated: false,
        }
    }

    /// Create a negated initial state fact.
    pub fn negated(predicate: impl Into<String>) -> Self {
        Self {
            predicate: predicate.into(),
            negated: true,
        }
    }
}

/// A constraint that must hold throughout the plan.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanConstraint {
    /// The constraint in ASP format.
    pub expression: String,

    /// Whether this is a hard or soft constraint.
    pub hard: bool,

    /// Penalty for violating a soft constraint.
    pub penalty: u32,

    /// Human-readable description.
    pub description: Option<String>,
}

impl PlanConstraint {
    /// Create a hard constraint.
    pub fn hard(expression: impl Into<String>) -> Self {
        Self {
            expression: expression.into(),
            hard: true,
            penalty: 0,
            description: None,
        }
    }

    /// Create a soft constraint with penalty.
    pub fn soft(expression: impl Into<String>, penalty: u32) -> Self {
        Self {
            expression: expression.into(),
            hard: false,
            penalty,
            description: None,
        }
    }

    /// Add a description.
    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }
}

/// Temporal constraint between actions.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum TemporalConstraint {
    /// Action A must happen before action B.
    Before {
        action_a: String,
        action_b: String,
    },

    /// Action A must happen immediately before action B.
    ImmediatelyBefore {
        action_a: String,
        action_b: String,
    },

    /// Actions must happen at the same time step.
    Concurrent {
        actions: Vec<String>,
    },

    /// Action must happen within time window.
    Within {
        action: String,
        min_step: Option<u32>,
        max_step: Option<u32>,
    },
}

/// A complete planning problem.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanningProblem {
    /// Unique problem ID.
    pub id: ProblemId,

    /// Problem name.
    pub name: String,

    /// Human-readable description.
    pub description: Option<String>,

    /// Initial state facts.
    pub initial_state: Vec<InitialState>,

    /// Goal conditions.
    pub goals: Vec<Goal>,

    /// Constraints that must hold.
    pub constraints: Vec<PlanConstraint>,

    /// Temporal constraints.
    pub temporal_constraints: Vec<TemporalConstraint>,

    /// Maximum plan length (time horizon).
    pub max_steps: u32,

    /// Minimum plan length (if any).
    pub min_steps: Option<u32>,

    /// Optimization objective.
    pub optimization: Option<Optimization>,

    /// Objects in the problem domain.
    pub objects: HashMap<String, Vec<String>>,

    /// Domain name to use.
    pub domain: Option<String>,

    /// Additional context from NL request.
    pub context: Option<String>,

    /// Metadata.
    pub metadata: HashMap<String, serde_json::Value>,
}

/// Optimization objective.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Optimization {
    /// Minimize plan length.
    MinimizeSteps,

    /// Minimize total cost.
    MinimizeCost,

    /// Maximize goal satisfaction (for soft goals).
    MaximizeGoals,

    /// Custom optimization expression.
    Custom { expression: String, minimize: bool },
}

impl PlanningProblem {
    /// Create a new planning problem.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            description: None,
            initial_state: Vec::new(),
            goals: Vec::new(),
            constraints: Vec::new(),
            temporal_constraints: Vec::new(),
            max_steps: 20,
            min_steps: None,
            optimization: Some(Optimization::MinimizeSteps),
            objects: HashMap::new(),
            domain: None,
            context: None,
            metadata: HashMap::new(),
        }
    }

    /// Set the description.
    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Add an initial state fact.
    pub fn with_initial_state(mut self, predicate: impl Into<String>) -> Self {
        self.initial_state.push(InitialState::fact(predicate));
        self
    }

    /// Add a negated initial state.
    pub fn with_initial_negation(mut self, predicate: impl Into<String>) -> Self {
        self.initial_state.push(InitialState::negated(predicate));
        self
    }

    /// Add a required goal.
    pub fn with_goal(mut self, predicate: impl Into<String>) -> Self {
        self.goals.push(Goal::required(predicate));
        self
    }

    /// Add an optional goal with priority.
    pub fn with_optional_goal(mut self, predicate: impl Into<String>, priority: u32) -> Self {
        self.goals.push(Goal::optional(predicate, priority));
        self
    }

    /// Add a hard constraint.
    pub fn with_constraint(mut self, expression: impl Into<String>) -> Self {
        self.constraints.push(PlanConstraint::hard(expression));
        self
    }

    /// Add a soft constraint.
    pub fn with_soft_constraint(mut self, expression: impl Into<String>, penalty: u32) -> Self {
        self.constraints.push(PlanConstraint::soft(expression, penalty));
        self
    }

    /// Add a temporal constraint.
    pub fn with_temporal_constraint(mut self, constraint: TemporalConstraint) -> Self {
        self.temporal_constraints.push(constraint);
        self
    }

    /// Set maximum steps.
    pub fn with_max_steps(mut self, max: u32) -> Self {
        self.max_steps = max;
        self
    }

    /// Set minimum steps.
    pub fn with_min_steps(mut self, min: u32) -> Self {
        self.min_steps = Some(min);
        self
    }

    /// Set optimization objective.
    pub fn with_optimization(mut self, opt: Optimization) -> Self {
        self.optimization = Some(opt);
        self
    }

    /// Add objects of a type.
    pub fn with_objects(mut self, type_name: impl Into<String>, objects: Vec<String>) -> Self {
        self.objects.insert(type_name.into(), objects);
        self
    }

    /// Set the domain.
    pub fn with_domain(mut self, domain: impl Into<String>) -> Self {
        self.domain = Some(domain.into());
        self
    }

    /// Set context from NL request.
    pub fn with_context(mut self, context: impl Into<String>) -> Self {
        self.context = Some(context.into());
        self
    }

    /// Add metadata.
    pub fn with_metadata(mut self, key: impl Into<String>, value: serde_json::Value) -> Self {
        self.metadata.insert(key.into(), value);
        self
    }

    /// Validate the problem specification.
    pub fn validate(&self) -> AspResult<()> {
        if self.name.is_empty() {
            return Err(AspError::invalid_problem("Problem name is required"));
        }

        if self.goals.is_empty() {
            return Err(AspError::invalid_problem("At least one goal is required"));
        }

        if self.max_steps == 0 {
            return Err(AspError::invalid_problem("max_steps must be > 0"));
        }

        if let Some(min) = self.min_steps {
            if min > self.max_steps {
                return Err(AspError::invalid_problem(
                    "min_steps cannot be greater than max_steps",
                ));
            }
        }

        // Validate predicates have valid syntax (basic check)
        for state in &self.initial_state {
            self.validate_predicate(&state.predicate)?;
        }

        for goal in &self.goals {
            self.validate_predicate(&goal.predicate)?;
        }

        Ok(())
    }

    /// Basic predicate syntax validation.
    fn validate_predicate(&self, predicate: &str) -> AspResult<()> {
        let predicate = predicate.trim();

        if predicate.is_empty() {
            return Err(AspError::invalid_problem("Empty predicate"));
        }

        // Check for balanced parentheses
        let mut depth = 0i32;
        for ch in predicate.chars() {
            match ch {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth < 0 {
                        return Err(AspError::invalid_problem(format!(
                            "Unbalanced parentheses in predicate: {}",
                            predicate
                        )));
                    }
                }
                _ => {}
            }
        }

        if depth != 0 {
            return Err(AspError::invalid_problem(format!(
                "Unbalanced parentheses in predicate: {}",
                predicate
            )));
        }

        Ok(())
    }

    /// Get all required goals.
    pub fn required_goals(&self) -> Vec<&Goal> {
        self.goals.iter().filter(|g| g.required).collect()
    }

    /// Get all optional goals.
    pub fn optional_goals(&self) -> Vec<&Goal> {
        self.goals.iter().filter(|g| !g.required).collect()
    }

    /// Get hard constraints.
    pub fn hard_constraints(&self) -> Vec<&PlanConstraint> {
        self.constraints.iter().filter(|c| c.hard).collect()
    }

    /// Get soft constraints.
    pub fn soft_constraints(&self) -> Vec<&PlanConstraint> {
        self.constraints.iter().filter(|c| !c.hard).collect()
    }

    /// Relax the problem by making some hard constraints soft.
    pub fn relax(&self) -> Self {
        let mut relaxed = self.clone();

        // Convert non-essential constraints to soft
        for constraint in &mut relaxed.constraints {
            if constraint.hard {
                constraint.hard = false;
                constraint.penalty = 100;
            }
        }

        // Make optional goals more optional
        for goal in &mut relaxed.goals {
            if !goal.required {
                goal.priority = goal.priority.saturating_sub(10);
            }
        }

        relaxed
    }

    /// Create a simplified version with fewer constraints.
    pub fn simplify(&self) -> Self {
        let mut simplified = self.clone();

        // Keep only required goals
        simplified.goals.retain(|g| g.required);

        // Keep only hard constraints
        simplified.constraints.retain(|c| c.hard);

        // Remove temporal constraints
        simplified.temporal_constraints.clear();

        // Increase max_steps to give more flexibility
        simplified.max_steps = (simplified.max_steps as f32 * 1.5) as u32;

        simplified
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_problem_creation() {
        let problem = PlanningProblem::new("fetch_cup")
            .with_description("Fetch a cup from the kitchen")
            .with_initial_state("at(robot, living_room)")
            .with_initial_state("at(cup, kitchen)")
            .with_goal("holding(robot, cup)")
            .with_constraint("not near(human, robot)")
            .with_max_steps(10);

        assert_eq!(problem.name, "fetch_cup");
        assert_eq!(problem.initial_state.len(), 2);
        assert_eq!(problem.goals.len(), 1);
        assert_eq!(problem.constraints.len(), 1);
        assert_eq!(problem.max_steps, 10);
    }

    #[test]
    fn test_problem_validation() {
        let valid = PlanningProblem::new("test")
            .with_goal("done");

        assert!(valid.validate().is_ok());

        let empty_name = PlanningProblem {
            id: Uuid::new_v4(),
            name: String::new(),
            goals: vec![Goal::required("test")],
            ..Default::default()
        };
        assert!(empty_name.validate().is_err());

        let no_goals = PlanningProblem::new("test");
        assert!(no_goals.validate().is_err());
    }

    #[test]
    fn test_predicate_validation() {
        let problem = PlanningProblem::new("test").with_goal("valid(a, b)");
        assert!(problem.validate().is_ok());

        let unbalanced = PlanningProblem::new("test").with_goal("invalid(a, b");
        assert!(unbalanced.validate().is_err());
    }

    #[test]
    fn test_goal_types() {
        let problem = PlanningProblem::new("test")
            .with_goal("required_goal")
            .with_optional_goal("optional_goal", 50);

        assert_eq!(problem.required_goals().len(), 1);
        assert_eq!(problem.optional_goals().len(), 1);
    }

    #[test]
    fn test_constraint_types() {
        let problem = PlanningProblem::new("test")
            .with_goal("done")
            .with_constraint("hard_constraint")
            .with_soft_constraint("soft_constraint", 10);

        assert_eq!(problem.hard_constraints().len(), 1);
        assert_eq!(problem.soft_constraints().len(), 1);
    }

    #[test]
    fn test_problem_relaxation() {
        let problem = PlanningProblem::new("test")
            .with_goal("done")
            .with_constraint("must_hold");

        let relaxed = problem.relax();
        assert!(relaxed.soft_constraints().len() >= problem.hard_constraints().len());
    }

    #[test]
    fn test_problem_simplification() {
        let problem = PlanningProblem::new("test")
            .with_goal("required")
            .with_optional_goal("optional", 50)
            .with_constraint("hard")
            .with_soft_constraint("soft", 10)
            .with_temporal_constraint(TemporalConstraint::Before {
                action_a: "a".into(),
                action_b: "b".into(),
            });

        let simplified = problem.simplify();
        assert_eq!(simplified.goals.len(), 1);
        assert_eq!(simplified.constraints.len(), 1);
        assert!(simplified.temporal_constraints.is_empty());
    }
}

impl Default for PlanningProblem {
    fn default() -> Self {
        Self::new("unnamed")
    }
}
