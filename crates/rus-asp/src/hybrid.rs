//! Hybrid LLM + ASP planning mode.
//!
//! Combines natural language understanding (via LLM) with constraint-satisfying
//! planning (via ASP/Clingo) for robust plan generation.
//!
//! # Pipeline
//!
//! ```text
//! User Request (NL)
//!       ↓
//! LLM (problem synthesis)
//!       ↓
//! PlanningProblem
//!       ↓
//! ASP Encoder
//!       ↓
//! Clingo Solver
//!       ↓
//! Answer Sets
//!       ↓
//! Plan Translator
//!       ↓
//! Executable Plan
//! ```

use crate::domain::Domain;
use crate::encoder::AspEncoder;
use crate::error::{AspError, AspResult};
use crate::parser::AnswerSet;
use crate::problem::{Goal, InitialState, PlanningProblem};
use crate::solver::{AspSolver, SolverConfig, SolverResult};
use crate::translator::PlanTranslator;
use rus_skills::plan::Plan;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use tracing::{debug, info, warn};

/// Configuration for the hybrid planner.
#[derive(Debug, Clone)]
pub struct HybridPlannerConfig {
    /// Solver configuration.
    pub solver: SolverConfig,

    /// Maximum attempts for constraint relaxation.
    pub max_relaxation_attempts: u32,

    /// Whether to use incremental solving.
    pub incremental_solving: bool,

    /// Minimum horizon for incremental solving.
    pub min_horizon: u32,

    /// Maximum horizon for incremental solving.
    pub max_horizon: u32,

    /// Whether to cache domain models.
    pub cache_domains: bool,
}

impl Default for HybridPlannerConfig {
    fn default() -> Self {
        Self {
            solver: SolverConfig::default(),
            max_relaxation_attempts: 3,
            incremental_solving: true,
            min_horizon: 5,
            max_horizon: 30,
            cache_domains: true,
        }
    }
}

/// Schema for LLM to generate planning problems.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProblemGenerationSchema {
    /// Problem name.
    pub name: String,

    /// Goal predicates.
    pub goals: Vec<GoalSpec>,

    /// Initial state facts.
    pub initial_state: Vec<String>,

    /// Constraints.
    pub constraints: Vec<ConstraintSpec>,

    /// Objects by type.
    pub objects: HashMap<String, Vec<String>>,

    /// Preferred actions (hints).
    pub preferred_actions: Vec<String>,

    /// Context from the original request.
    pub context: Option<String>,
}

/// Goal specification from LLM.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoalSpec {
    /// Goal predicate.
    pub predicate: String,

    /// Whether required.
    #[serde(default = "default_true")]
    pub required: bool,

    /// Priority for soft goals.
    #[serde(default = "default_priority")]
    pub priority: u32,
}

fn default_true() -> bool {
    true
}

fn default_priority() -> u32 {
    100
}

/// Constraint specification from LLM.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConstraintSpec {
    /// Constraint expression.
    pub expression: String,

    /// Whether hard constraint.
    #[serde(default = "default_true")]
    pub hard: bool,
}

impl ProblemGenerationSchema {
    /// Convert to PlanningProblem.
    pub fn to_problem(&self) -> PlanningProblem {
        let mut problem = PlanningProblem::new(&self.name);

        // Add initial state
        for state in &self.initial_state {
            problem = problem.with_initial_state(state);
        }

        // Add goals
        for goal in &self.goals {
            if goal.required {
                problem.goals.push(Goal::required(&goal.predicate));
            } else {
                problem
                    .goals
                    .push(Goal::optional(&goal.predicate, goal.priority));
            }
        }

        // Add constraints
        for constraint in &self.constraints {
            if constraint.hard {
                problem = problem.with_constraint(&constraint.expression);
            } else {
                problem = problem.with_soft_constraint(&constraint.expression, 50);
            }
        }

        // Add objects
        for (type_name, objects) in &self.objects {
            problem = problem.with_objects(type_name, objects.clone());
        }

        // Add context
        if let Some(ref ctx) = self.context {
            problem = problem.with_context(ctx);
        }

        problem
    }
}

/// Result from the hybrid planner.
#[derive(Debug, Clone)]
pub struct HybridPlanResult {
    /// Generated plan.
    pub plan: Plan,

    /// The planning problem used.
    pub problem: PlanningProblem,

    /// Solver result.
    pub solver_result: SolverResult,

    /// Number of relaxation attempts.
    pub relaxation_attempts: u32,

    /// Whether constraints were relaxed.
    pub constraints_relaxed: bool,

    /// Total planning time in milliseconds.
    pub total_time_ms: u64,
}

/// Hybrid planner combining LLM and ASP.
pub struct HybridPlanner {
    /// Configuration.
    config: HybridPlannerConfig,

    /// ASP solver.
    solver: AspSolver,

    /// Plan translator.
    translator: PlanTranslator,

    /// Domain cache.
    domain_cache: parking_lot::RwLock<HashMap<String, Domain>>,
}

impl HybridPlanner {
    /// Create a new hybrid planner.
    pub fn new(config: HybridPlannerConfig) -> AspResult<Self> {
        let solver = AspSolver::with_config(config.solver.clone())?;
        let translator = PlanTranslator::new().with_robot_defaults();

        Ok(Self {
            config,
            solver,
            translator,
            domain_cache: parking_lot::RwLock::new(HashMap::new()),
        })
    }

    /// Create with default configuration.
    pub fn with_defaults() -> AspResult<Self> {
        Self::new(HybridPlannerConfig::default())
    }

    /// Set a custom translator.
    pub fn with_translator(mut self, translator: PlanTranslator) -> Self {
        self.translator = translator;
        self
    }

    /// Cache a domain.
    pub fn cache_domain(&self, name: &str, domain: Domain) {
        self.domain_cache.write().insert(name.to_string(), domain);
    }

    /// Get a cached domain.
    pub fn get_domain(&self, name: &str) -> Option<Domain> {
        self.domain_cache.read().get(name).cloned()
    }

    /// Plan from a problem schema (as would be generated by LLM).
    pub async fn plan_from_schema(
        &self,
        schema: &ProblemGenerationSchema,
        domain: &Domain,
    ) -> AspResult<HybridPlanResult> {
        let problem = schema.to_problem();
        self.plan(&problem, domain).await
    }

    /// Plan from a PlanningProblem.
    pub async fn plan(
        &self,
        problem: &PlanningProblem,
        domain: &Domain,
    ) -> AspResult<HybridPlanResult> {
        let start = std::time::Instant::now();
        let mut current_problem = problem.clone();
        let mut relaxation_attempts = 0;
        let mut constraints_relaxed = false;

        info!(problem = %problem.name, "Starting hybrid planning");

        // Try solving with incremental horizon if enabled
        let solver_result = if self.config.incremental_solving {
            self.solve_incremental(domain, &current_problem).await
        } else {
            self.solver.solve(domain, &current_problem).await
        };

        // Handle result
        let solver_result = match solver_result {
            Ok(result) if result.is_success() => result,
            Ok(_) | Err(AspError::Unsatisfiable { .. }) | Err(AspError::NoAnswerSets) => {
                // Try constraint relaxation
                info!("Initial solve failed, attempting relaxation");

                loop {
                    relaxation_attempts += 1;
                    constraints_relaxed = true;

                    if relaxation_attempts > self.config.max_relaxation_attempts {
                        return Err(AspError::unsatisfiable(
                            "Could not find solution after maximum relaxation attempts",
                        ));
                    }

                    current_problem = current_problem.relax();
                    debug!(attempt = relaxation_attempts, "Relaxed constraints");

                    let result = if self.config.incremental_solving {
                        self.solve_incremental(domain, &current_problem).await?
                    } else {
                        self.solver.solve(domain, &current_problem).await?
                    };

                    if result.is_success() {
                        break result;
                    }
                }
            }
            Err(e) => return Err(e),
        };

        // Translate to plan
        let answer_set = solver_result
            .best_answer()
            .ok_or_else(|| AspError::NoAnswerSets)?;

        let plan = self
            .translator
            .translate(answer_set, &current_problem, Some(domain))?;

        let total_time_ms = start.elapsed().as_millis() as u64;

        info!(
            problem = %problem.name,
            steps = plan.steps.len(),
            time_ms = total_time_ms,
            relaxed = constraints_relaxed,
            "Planning complete"
        );

        Ok(HybridPlanResult {
            plan,
            problem: current_problem,
            solver_result,
            relaxation_attempts,
            constraints_relaxed,
            total_time_ms,
        })
    }

    /// Solve incrementally with increasing horizon.
    async fn solve_incremental(
        &self,
        domain: &Domain,
        problem: &PlanningProblem,
    ) -> AspResult<SolverResult> {
        self.solver
            .solve_incremental(
                domain,
                problem,
                self.config.min_horizon,
                self.config.max_horizon,
            )
            .await
    }

    /// Check if the solver is available.
    pub async fn check_solver(&self) -> AspResult<bool> {
        self.solver.check_available().await
    }

    /// Get solver version.
    pub async fn solver_version(&self) -> AspResult<String> {
        self.solver.version().await
    }
}

/// Prompt template for LLM to generate planning problems.
pub fn problem_generation_prompt(request: &str, domain_description: &str) -> String {
    format!(
        r#"You are a planning problem generator. Convert the following natural language request into a structured planning problem.

DOMAIN:
{domain_description}

USER REQUEST:
{request}

Generate a JSON object with the following structure:
{{
    "name": "descriptive_problem_name",
    "goals": [
        {{"predicate": "goal_predicate(args)", "required": true, "priority": 100}}
    ],
    "initial_state": ["fact1(args)", "fact2(args)"],
    "constraints": [
        {{"expression": "constraint_expression", "hard": true}}
    ],
    "objects": {{
        "type_name": ["object1", "object2"]
    }},
    "preferred_actions": ["action1", "action2"],
    "context": "original context for reference"
}}

Rules:
1. Use predicates and actions from the domain
2. Include all relevant initial state facts
3. Mark safety-critical constraints as hard
4. Include any objects mentioned or implied
5. Be precise with predicate arguments

JSON Output:"#,
        domain_description = domain_description,
        request = request
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{Action, Fluent};

    fn create_test_domain() -> Domain {
        Domain::new("robot_domain")
            .with_fluent(
                Fluent::new("at")
                    .with_parameter("obj", "object")
                    .with_parameter("loc", "location"),
            )
            .with_fluent(Fluent::new("holding").with_parameter("obj", "object"))
            .with_action(
                Action::new("move")
                    .with_parameter("from", "location")
                    .with_parameter("to", "location")
                    .with_precondition("at(robot, from)")
                    .with_add_effect("at(robot, to)")
                    .with_delete_effect("at(robot, from)"),
            )
            .with_action(
                Action::new("pick")
                    .with_parameter("obj", "object")
                    .with_precondition("at(robot, L)")
                    .with_precondition("at(obj, L)")
                    .with_add_effect("holding(obj)")
                    .with_delete_effect("at(obj, L)"),
            )
    }

    #[test]
    fn test_problem_generation_schema() {
        let schema = ProblemGenerationSchema {
            name: "fetch_cup".to_string(),
            goals: vec![GoalSpec {
                predicate: "holding(cup)".to_string(),
                required: true,
                priority: 100,
            }],
            initial_state: vec![
                "at(robot, kitchen)".to_string(),
                "at(cup, living_room)".to_string(),
            ],
            constraints: vec![ConstraintSpec {
                expression: "not near(robot, fragile_item)".to_string(),
                hard: true,
            }],
            objects: HashMap::from([
                (
                    "location".to_string(),
                    vec!["kitchen".to_string(), "living_room".to_string()],
                ),
                ("object".to_string(), vec!["cup".to_string()]),
            ]),
            preferred_actions: vec!["move".to_string(), "pick".to_string()],
            context: Some("User asked to fetch a cup".to_string()),
        };

        let problem = schema.to_problem();

        assert_eq!(problem.name, "fetch_cup");
        assert_eq!(problem.goals.len(), 1);
        assert_eq!(problem.initial_state.len(), 2);
        assert_eq!(problem.constraints.len(), 1);
    }

    #[test]
    fn test_hybrid_planner_config() {
        let config = HybridPlannerConfig::default();
        assert_eq!(config.max_relaxation_attempts, 3);
        assert!(config.incremental_solving);
    }

    #[test]
    fn test_problem_generation_prompt() {
        let prompt = problem_generation_prompt(
            "Fetch the cup from the kitchen",
            "Robot can move, pick, and place objects",
        );

        assert!(prompt.contains("Fetch the cup"));
        assert!(prompt.contains("Robot can move"));
        assert!(prompt.contains("JSON Output"));
    }

    #[tokio::test]
    async fn test_hybrid_planner_creation() {
        let planner = HybridPlanner::with_defaults();
        assert!(planner.is_ok());
    }

    #[test]
    fn test_domain_caching() {
        let planner = HybridPlanner::with_defaults().unwrap();
        let domain = create_test_domain();

        planner.cache_domain("robot", domain.clone());

        let cached = planner.get_domain("robot");
        assert!(cached.is_some());
        assert_eq!(cached.unwrap().name, "robot_domain");
    }
}
