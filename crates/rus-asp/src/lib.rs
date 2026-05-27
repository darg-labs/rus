//! Answer Set Programming (ASP) integration for constraint-satisfying planning.
//!
//! This crate provides integration with Clingo for generating plans that satisfy
//! complex constraints. It bridges natural language requests (via LLM) with
//! formal constraint solving.
//!
//! # Architecture
//!
//! ```text
//! NL Request → LLM → PlanningProblem → ASP Encoder → Clingo → Answer Sets → Plan
//! ```
//!
//! # Example
//!
//! ```rust,ignore
//! use rus_asp::{PlanningProblem, AspSolver, Domain};
//!
//! // Load domain model
//! let domain = Domain::load("robot_domain.lp")?;
//!
//! // Create planning problem
//! let problem = PlanningProblem::new("fetch_object")
//!     .with_goal("holding(cup)")
//!     .with_initial_state("at(robot, kitchen)")
//!     .with_constraint("not near(human, robot)");
//!
//! // Solve
//! let solver = AspSolver::new()?;
//! let answer_sets = solver.solve(&domain, &problem).await?;
//!
//! // Convert to plan
//! let plan = answer_sets.first().unwrap().to_plan()?;
//! ```

pub mod conflict;
pub mod domain;
pub mod encoder;
pub mod error;
pub mod grounding;
pub mod hybrid;
pub mod parser;
pub mod problem;
pub mod solver;
pub mod translator;
pub mod validate;

// Re-exports
pub use conflict::ConflictExplanation;
pub use domain::{Action, Constraint, Domain, DomainLoader, Fluent, TypeDef};
pub use encoder::AspEncoder;
pub use error::{AspError, AspResult};
pub use grounding::{GroundingIssue, GroundingKind, GroundingReport, Severity};
pub use hybrid::{
    ConstraintSpec, GoalSpec, HybridPlanner, HybridPlannerConfig, HybridPlanResult,
    ProblemGenerationSchema,
};
pub use parser::{AnswerSet, AnswerSetParser, Atom};
pub use problem::{Goal, InitialState, PlanningProblem};
pub use solver::{AspSolver, SolverConfig, SolverResult};
pub use translator::PlanTranslator;
pub use validate::{PlanStep, ValidationReport};
