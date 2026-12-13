//! ASP encoder for generating Clingo programs from planning problems.
//!
//! Converts domain models and planning problems into valid Clingo syntax.

use crate::domain::Domain;
use crate::error::{AspError, AspResult};
use crate::problem::{Optimization, PlanningProblem, TemporalConstraint};

/// Encoder for generating ASP programs.
pub struct AspEncoder {
    /// Include comments in output.
    include_comments: bool,

    /// Include debugging statements.
    include_debug: bool,

    /// Custom encoding options.
    options: EncoderOptions,
}

/// Options for the encoder.
#[derive(Debug, Clone)]
pub struct EncoderOptions {
    /// Use parallel mode encoding.
    pub parallel_mode: bool,

    /// Include optimization statements.
    pub include_optimization: bool,

    /// Use incremental mode.
    pub incremental: bool,

    /// Maximum number of answer sets to find.
    pub max_models: Option<u32>,
}

impl Default for EncoderOptions {
    fn default() -> Self {
        Self {
            parallel_mode: false,
            include_optimization: true,
            incremental: false,
            max_models: Some(1),
        }
    }
}

impl AspEncoder {
    /// Create a new encoder.
    pub fn new() -> Self {
        Self {
            include_comments: true,
            include_debug: false,
            options: EncoderOptions::default(),
        }
    }

    /// Enable or disable comments.
    pub fn with_comments(mut self, include: bool) -> Self {
        self.include_comments = include;
        self
    }

    /// Enable or disable debug statements.
    pub fn with_debug(mut self, include: bool) -> Self {
        self.include_debug = include;
        self
    }

    /// Set encoder options.
    pub fn with_options(mut self, options: EncoderOptions) -> Self {
        self.options = options;
        self
    }

    /// Encode a complete planning problem with domain.
    pub fn encode(&self, domain: &Domain, problem: &PlanningProblem) -> AspResult<String> {
        let mut parts = Vec::new();

        // Header
        if self.include_comments {
            parts.push(self.encode_header(domain, problem));
        }

        // Constants
        parts.push(self.encode_constants(problem));

        // Domain encoding
        parts.push(domain.to_asp());

        // Problem-specific objects
        parts.push(self.encode_objects(problem));

        // Initial state
        parts.push(self.encode_initial_state(problem)?);

        // Goals
        parts.push(self.encode_goals(problem)?);

        // Constraints
        parts.push(self.encode_constraints(problem)?);

        // Temporal constraints
        parts.push(self.encode_temporal_constraints(problem)?);

        // Optimization
        if self.options.include_optimization {
            if let Some(ref opt) = problem.optimization {
                parts.push(self.encode_optimization(opt)?);
            }
        }

        // Show statements
        parts.push(self.encode_show_statements());

        Ok(parts.join("\n\n"))
    }

    /// Encode just the problem (without domain).
    pub fn encode_problem(&self, problem: &PlanningProblem) -> AspResult<String> {
        let mut parts = Vec::new();

        // Header
        if self.include_comments {
            parts.push(format!(
                "% Problem: {}\n% Generated for ASP solving",
                problem.name
            ));
        }

        // Constants
        parts.push(self.encode_constants(problem));

        // Objects
        parts.push(self.encode_objects(problem));

        // Initial state
        parts.push(self.encode_initial_state(problem)?);

        // Goals
        parts.push(self.encode_goals(problem)?);

        // Constraints
        parts.push(self.encode_constraints(problem)?);

        // Temporal constraints
        parts.push(self.encode_temporal_constraints(problem)?);

        // Optimization
        if self.options.include_optimization {
            if let Some(ref opt) = problem.optimization {
                parts.push(self.encode_optimization(opt)?);
            }
        }

        Ok(parts.join("\n\n"))
    }

    /// Encode header comments.
    fn encode_header(&self, domain: &Domain, problem: &PlanningProblem) -> String {
        let mut lines = Vec::new();
        lines.push(format!("% Domain: {}", domain.name));
        lines.push(format!("% Problem: {}", problem.name));
        lines.push(format!("% Horizon: {}", problem.max_steps));
        lines.push(format!(
            "% Generated: {}",
            chrono::Utc::now().format("%Y-%m-%d %H:%M:%S UTC")
        ));

        if let Some(ref desc) = problem.description {
            lines.push(format!("% Description: {}", desc));
        }

        lines.join("\n")
    }

    /// Encode constants.
    fn encode_constants(&self, problem: &PlanningProblem) -> String {
        let mut lines = Vec::new();

        if self.include_comments {
            lines.push("% Constants".to_string());
        }

        lines.push(format!("#const horizon = {}.", problem.max_steps));

        if let Some(min) = problem.min_steps {
            lines.push(format!("#const min_steps = {}.", min));
        }

        lines.join("\n")
    }

    /// Encode problem objects.
    fn encode_objects(&self, problem: &PlanningProblem) -> String {
        if problem.objects.is_empty() {
            return String::new();
        }

        let mut lines = Vec::new();

        if self.include_comments {
            lines.push("% Objects".to_string());
        }

        for (type_name, objects) in &problem.objects {
            for obj in objects {
                lines.push(format!("{}({}).", type_name, obj));
            }
        }

        lines.join("\n")
    }

    /// Encode initial state.
    fn encode_initial_state(&self, problem: &PlanningProblem) -> AspResult<String> {
        let mut lines = Vec::new();

        if self.include_comments {
            lines.push("% Initial state".to_string());
        }

        for state in &problem.initial_state {
            if state.negated {
                lines.push(format!("-holds({}, 0).", state.predicate));
            } else {
                lines.push(format!("holds({}, 0).", state.predicate));
            }
        }

        if lines.len() == 1 && self.include_comments {
            // Only comment, no actual state
            lines.push("% (no initial state specified)".to_string());
        }

        Ok(lines.join("\n"))
    }

    /// Encode goals.
    fn encode_goals(&self, problem: &PlanningProblem) -> AspResult<String> {
        let mut lines = Vec::new();

        if self.include_comments {
            lines.push("% Goals".to_string());
        }

        // Required goals
        for goal in problem.required_goals() {
            lines.push(format!(":- not holds({}, horizon).", goal.predicate));
        }

        // Optional goals with priorities
        let optional = problem.optional_goals();
        if !optional.is_empty() {
            lines.push("\n% Optional goals".to_string());
            for goal in optional {
                // Soft constraint using weak constraints
                lines.push(format!(
                    ":~ not holds({}, horizon). [{}, goal]",
                    goal.predicate, goal.priority
                ));
            }
        }

        if problem.goals.is_empty() {
            return Err(AspError::invalid_problem("No goals specified"));
        }

        Ok(lines.join("\n"))
    }

    /// Encode constraints.
    fn encode_constraints(&self, problem: &PlanningProblem) -> AspResult<String> {
        if problem.constraints.is_empty() {
            return Ok(String::new());
        }

        let mut lines = Vec::new();

        if self.include_comments {
            lines.push("% Constraints".to_string());
        }

        for constraint in &problem.constraints {
            if constraint.hard {
                // Hard constraint
                lines.push(format!(":- {}.", constraint.expression));
            } else {
                // Soft constraint with penalty
                lines.push(format!(
                    ":~ {}. [{}, constraint]",
                    constraint.expression, constraint.penalty
                ));
            }
        }

        Ok(lines.join("\n"))
    }

    /// Encode temporal constraints.
    fn encode_temporal_constraints(&self, problem: &PlanningProblem) -> AspResult<String> {
        if problem.temporal_constraints.is_empty() {
            return Ok(String::new());
        }

        let mut lines = Vec::new();

        if self.include_comments {
            lines.push("% Temporal constraints".to_string());
        }

        for tc in &problem.temporal_constraints {
            match tc {
                TemporalConstraint::Before { action_a, action_b } => {
                    // A must happen before B
                    lines.push(format!(
                        ":- occurs({}, T1), occurs({}, T2), T1 >= T2.",
                        action_a, action_b
                    ));
                }

                TemporalConstraint::ImmediatelyBefore { action_a, action_b } => {
                    // A must happen immediately before B
                    lines.push(format!(
                        ":- occurs({}, T), occurs({}, T+1), not occurs({}, T).",
                        action_b, action_b, action_a
                    ));
                    lines.push(format!(
                        ":- occurs({}, T1), occurs({}, T2), T2 != T1 + 1.",
                        action_a, action_b
                    ));
                }

                TemporalConstraint::Concurrent { actions } => {
                    // All actions must happen at the same time
                    if actions.len() >= 2 {
                        for i in 0..actions.len() - 1 {
                            lines.push(format!(
                                ":- occurs({}, T1), occurs({}, T2), T1 != T2.",
                                actions[i],
                                actions[i + 1]
                            ));
                        }
                    }
                }

                TemporalConstraint::Within {
                    action,
                    min_step,
                    max_step,
                } => {
                    if let Some(min) = min_step {
                        lines.push(format!(":- occurs({}, T), T < {}.", action, min));
                    }
                    if let Some(max) = max_step {
                        lines.push(format!(":- occurs({}, T), T > {}.", action, max));
                    }
                }
            }
        }

        Ok(lines.join("\n"))
    }

    /// Encode optimization objective.
    fn encode_optimization(&self, opt: &Optimization) -> AspResult<String> {
        let mut lines = Vec::new();

        if self.include_comments {
            lines.push("% Optimization".to_string());
        }

        match opt {
            Optimization::MinimizeSteps => {
                // Minimize the latest action
                lines.push("latest_action(T) :- occurs(_, T), not occurs(_, T+1).".to_string());
                lines.push("#minimize { T : latest_action(T) }.".to_string());
            }

            Optimization::MinimizeCost => {
                // Minimize total cost
                lines.push(
                    "total_cost(C) :- C = #sum { Cost, A, T : occurs(A, T), cost(A, Cost) }."
                        .to_string(),
                );
                lines.push("#minimize { C : total_cost(C) }.".to_string());
            }

            Optimization::MaximizeGoals => {
                // Maximize achieved optional goals (handled by weak constraints)
                lines.push("% Goal maximization via weak constraints".to_string());
            }

            Optimization::Custom {
                expression,
                minimize,
            } => {
                if *minimize {
                    lines.push(format!("#minimize {{ {} }}.", expression));
                } else {
                    lines.push(format!("#maximize {{ {} }}.", expression));
                }
            }
        }

        Ok(lines.join("\n"))
    }

    /// Encode show statements.
    fn encode_show_statements(&self) -> String {
        let mut lines = Vec::new();

        if self.include_comments {
            lines.push("% Output".to_string());
        }

        lines.push("#show occurs/2.".to_string());

        if self.include_debug {
            lines.push("#show holds/2.".to_string());
        }

        lines.join("\n")
    }

    /// Generate a minimal test program.
    pub fn generate_test_program() -> String {
        r#"
% Minimal test program
#const horizon = 5.
time(0..horizon).

% Simple action
action(wait).
{ occurs(wait, T) } :- time(T), T < horizon.

% Goal: something must happen
:- not occurs(wait, _).

#show occurs/2.
"#
        .trim()
        .to_string()
    }
}

impl Default for AspEncoder {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{Action, Fluent};
    use crate::problem::Goal;

    fn create_test_domain() -> Domain {
        Domain::new("test")
            .with_fluent(
                Fluent::new("at")
                    .with_parameter("obj", "object")
                    .with_parameter("loc", "location"),
            )
            .with_action(
                Action::new("move")
                    .with_parameter("from", "location")
                    .with_parameter("to", "location")
                    .with_precondition("at(robot, from)")
                    .with_add_effect("at(robot, to)")
                    .with_delete_effect("at(robot, from)"),
            )
    }

    fn create_test_problem() -> PlanningProblem {
        PlanningProblem::new("test_problem")
            .with_initial_state("at(robot, kitchen)")
            .with_goal("at(robot, bedroom)")
            .with_max_steps(10)
    }

    #[test]
    fn test_encoder_creation() {
        let encoder = AspEncoder::new();
        assert!(encoder.include_comments);
        assert!(!encoder.include_debug);
    }

    #[test]
    fn test_encode_constants() {
        let encoder = AspEncoder::new().with_comments(false);
        let problem = PlanningProblem::new("test").with_max_steps(15);

        let result = encoder.encode_constants(&problem);
        assert!(result.contains("horizon = 15"));
    }

    #[test]
    fn test_encode_initial_state() {
        let encoder = AspEncoder::new().with_comments(false);
        let problem = PlanningProblem::new("test")
            .with_initial_state("at(robot, home)")
            .with_initial_negation("holding(cup)")
            .with_goal("done");

        let result = encoder.encode_initial_state(&problem).unwrap();
        assert!(result.contains("holds(at(robot, home), 0)"));
        assert!(result.contains("-holds(holding(cup), 0)"));
    }

    #[test]
    fn test_encode_goals() {
        let encoder = AspEncoder::new().with_comments(false);
        let problem = PlanningProblem::new("test")
            .with_goal("at(robot, goal)")
            .with_optional_goal("clean(room)", 50);

        let result = encoder.encode_goals(&problem).unwrap();
        assert!(result.contains(":- not holds(at(robot, goal), horizon)"));
        assert!(result.contains(":~ not holds(clean(room), horizon)"));
    }

    #[test]
    fn test_encode_complete() {
        let encoder = AspEncoder::new();
        let domain = create_test_domain();
        let problem = create_test_problem();

        let result = encoder.encode(&domain, &problem).unwrap();

        // Check major sections present
        assert!(result.contains("% Domain: test"));
        assert!(result.contains("% Problem: test_problem"));
        assert!(result.contains("horizon = 10"));
        assert!(result.contains("holds(at(robot, kitchen), 0)"));
        assert!(result.contains(":- not holds(at(robot, bedroom), horizon)"));
        assert!(result.contains("#show occurs/2"));
    }

    #[test]
    fn test_encode_problem_only() {
        let encoder = AspEncoder::new();
        let problem = create_test_problem();

        let result = encoder.encode_problem(&problem).unwrap();

        assert!(result.contains("Problem: test_problem"));
        assert!(result.contains("holds(at(robot, kitchen), 0)"));
    }

    #[test]
    fn test_test_program() {
        let program = AspEncoder::generate_test_program();
        assert!(program.contains("horizon"));
        assert!(program.contains("action"));
        assert!(program.contains("occurs"));
    }
}
