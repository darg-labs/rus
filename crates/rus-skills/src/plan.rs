//! Plan schema and types for sequential skill execution.

use crate::types::SafetyLevel;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

/// Unique plan identifier.
pub type PlanId = Uuid;

/// Status of a plan execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanStatus {
    /// Plan has not started.
    Pending,
    /// Plan is currently executing.
    Running,
    /// Plan completed successfully.
    Succeeded,
    /// Plan failed.
    Failed,
    /// Plan was cancelled.
    Cancelled,
    /// Plan was paused.
    Paused,
}

impl PlanStatus {
    /// Check if the plan is still active.
    pub fn is_active(&self) -> bool {
        matches!(
            self,
            PlanStatus::Pending | PlanStatus::Running | PlanStatus::Paused
        )
    }

    /// Check if the plan has completed.
    pub fn is_complete(&self) -> bool {
        matches!(
            self,
            PlanStatus::Succeeded | PlanStatus::Failed | PlanStatus::Cancelled
        )
    }
}

impl std::fmt::Display for PlanStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PlanStatus::Pending => write!(f, "pending"),
            PlanStatus::Running => write!(f, "running"),
            PlanStatus::Succeeded => write!(f, "succeeded"),
            PlanStatus::Failed => write!(f, "failed"),
            PlanStatus::Cancelled => write!(f, "cancelled"),
            PlanStatus::Paused => write!(f, "paused"),
        }
    }
}

/// A precondition that must be met before a step can execute.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Precondition {
    /// Check that a state variable matches a value.
    StateEquals {
        /// Variable name.
        variable: String,
        /// Expected value.
        value: serde_json::Value,
    },

    /// Check that a state variable exists.
    StateExists {
        /// Variable name.
        variable: String,
    },

    /// Check that a previous step completed.
    StepCompleted {
        /// Step ID.
        step_id: String,
    },

    /// Check that a skill is available.
    SkillAvailable {
        /// Skill name.
        skill: String,
    },

    /// Custom expression (for future use with ASP).
    Expression {
        /// Expression string.
        expr: String,
    },

    /// All conditions must be true.
    All {
        /// Conditions.
        conditions: Vec<Precondition>,
    },

    /// Any condition must be true.
    Any {
        /// Conditions.
        conditions: Vec<Precondition>,
    },
}

impl Precondition {
    /// Create a state equals precondition.
    pub fn state_equals(variable: impl Into<String>, value: serde_json::Value) -> Self {
        Self::StateEquals {
            variable: variable.into(),
            value,
        }
    }

    /// Create a step completed precondition.
    pub fn step_completed(step_id: impl Into<String>) -> Self {
        Self::StepCompleted {
            step_id: step_id.into(),
        }
    }

    /// Create a skill available precondition.
    pub fn skill_available(skill: impl Into<String>) -> Self {
        Self::SkillAvailable {
            skill: skill.into(),
        }
    }
}

/// A postcondition that should be true after a step executes.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Postcondition {
    /// Set a state variable.
    SetState {
        /// Variable name.
        variable: String,
        /// Value to set.
        value: serde_json::Value,
    },

    /// Set a state variable from the step result.
    SetStateFromResult {
        /// Variable name.
        variable: String,
        /// JSON path in result.
        result_path: String,
    },

    /// Assert a condition.
    Assert {
        /// Condition to check.
        condition: Precondition,
        /// Error message if assertion fails.
        message: String,
    },
}

impl Postcondition {
    /// Create a set state postcondition.
    pub fn set_state(variable: impl Into<String>, value: serde_json::Value) -> Self {
        Self::SetState {
            variable: variable.into(),
            value,
        }
    }

    /// Create a set state from result postcondition.
    pub fn set_state_from_result(
        variable: impl Into<String>,
        result_path: impl Into<String>,
    ) -> Self {
        Self::SetStateFromResult {
            variable: variable.into(),
            result_path: result_path.into(),
        }
    }
}

/// A single step in a plan.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanStep {
    /// Unique step ID within the plan.
    pub id: String,

    /// Human-readable description.
    #[serde(default)]
    pub description: String,

    /// Skill to invoke.
    pub skill: String,

    /// Input parameters for the skill.
    #[serde(default)]
    pub input: serde_json::Value,

    /// Preconditions that must be met.
    #[serde(default)]
    pub preconditions: Vec<Precondition>,

    /// Postconditions to check/apply.
    #[serde(default)]
    pub postconditions: Vec<Postcondition>,

    /// Timeout for this step (overrides skill default).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_secs: Option<u64>,

    /// Number of retries on failure.
    #[serde(default)]
    pub max_retries: u32,

    /// Whether to continue plan on step failure.
    #[serde(default)]
    pub continue_on_failure: bool,

    /// Dependencies (step IDs that must complete first).
    #[serde(default)]
    pub depends_on: Vec<String>,
}

impl PlanStep {
    /// Create a new plan step.
    pub fn new(id: impl Into<String>, skill: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            description: String::new(),
            skill: skill.into(),
            input: serde_json::json!({}),
            preconditions: Vec::new(),
            postconditions: Vec::new(),
            timeout_secs: None,
            max_retries: 0,
            continue_on_failure: false,
            depends_on: Vec::new(),
        }
    }

    /// Set the description.
    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }

    /// Set the input.
    pub fn with_input(mut self, input: serde_json::Value) -> Self {
        self.input = input;
        self
    }

    /// Add a precondition.
    pub fn with_precondition(mut self, precondition: Precondition) -> Self {
        self.preconditions.push(precondition);
        self
    }

    /// Add a postcondition.
    pub fn with_postcondition(mut self, postcondition: Postcondition) -> Self {
        self.postconditions.push(postcondition);
        self
    }

    /// Set timeout.
    pub fn with_timeout(mut self, secs: u64) -> Self {
        self.timeout_secs = Some(secs);
        self
    }

    /// Set retries.
    pub fn with_retries(mut self, retries: u32) -> Self {
        self.max_retries = retries;
        self
    }

    /// Add a dependency.
    pub fn depends_on(mut self, step_id: impl Into<String>) -> Self {
        self.depends_on.push(step_id.into());
        self
    }

    /// Allow continuing on failure.
    pub fn continue_on_failure(mut self) -> Self {
        self.continue_on_failure = true;
        self
    }
}

/// A complete plan document.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Plan {
    /// Unique plan ID.
    pub id: PlanId,

    /// Plan name.
    pub name: String,

    /// Plan description.
    #[serde(default)]
    pub description: String,

    /// Schema version.
    #[serde(default = "default_version")]
    pub version: String,

    /// Steps in execution order.
    pub steps: Vec<PlanStep>,

    /// Initial state variables.
    #[serde(default)]
    pub initial_state: HashMap<String, serde_json::Value>,

    /// Required safety level (highest of all steps).
    #[serde(default)]
    pub safety_level: SafetyLevel,

    /// Creation timestamp.
    #[serde(default = "Utc::now")]
    pub created_at: DateTime<Utc>,

    /// Plan metadata.
    #[serde(default)]
    pub metadata: HashMap<String, serde_json::Value>,
}

fn default_version() -> String {
    "1.0".to_string()
}

impl Plan {
    /// Create a new plan.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            description: String::new(),
            version: default_version(),
            steps: Vec::new(),
            initial_state: HashMap::new(),
            safety_level: SafetyLevel::default(),
            created_at: Utc::now(),
            metadata: HashMap::new(),
        }
    }

    /// Set the description.
    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = description.into();
        self
    }

    /// Add a step.
    pub fn with_step(mut self, step: PlanStep) -> Self {
        self.steps.push(step);
        self
    }

    /// Set initial state.
    pub fn with_initial_state(mut self, key: impl Into<String>, value: serde_json::Value) -> Self {
        self.initial_state.insert(key.into(), value);
        self
    }

    /// Set safety level.
    pub fn with_safety_level(mut self, level: SafetyLevel) -> Self {
        self.safety_level = level;
        self
    }

    /// Validate the plan structure.
    pub fn validate(&self) -> Result<(), Vec<String>> {
        let mut errors = Vec::new();

        if self.name.is_empty() {
            errors.push("Plan name is required".to_string());
        }

        if self.steps.is_empty() {
            errors.push("Plan must have at least one step".to_string());
        }

        // Check for duplicate step IDs
        let mut step_ids = std::collections::HashSet::new();
        for step in &self.steps {
            if !step_ids.insert(&step.id) {
                errors.push(format!("Duplicate step ID: {}", step.id));
            }
        }

        // Check that dependencies reference valid steps
        for step in &self.steps {
            for dep in &step.depends_on {
                if !step_ids.contains(dep) {
                    errors.push(format!(
                        "Step '{}' depends on unknown step '{}'",
                        step.id, dep
                    ));
                }
            }
        }

        // Check for circular dependencies
        if let Err(e) = self.check_circular_dependencies() {
            errors.push(e);
        }

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    /// Check for circular dependencies.
    fn check_circular_dependencies(&self) -> Result<(), String> {
        let mut visited = std::collections::HashSet::new();
        let mut rec_stack = std::collections::HashSet::new();

        for step in &self.steps {
            if self.has_cycle(&step.id, &mut visited, &mut rec_stack) {
                return Err(format!(
                    "Circular dependency detected involving step '{}'",
                    step.id
                ));
            }
        }

        Ok(())
    }

    fn has_cycle(
        &self,
        step_id: &str,
        visited: &mut std::collections::HashSet<String>,
        rec_stack: &mut std::collections::HashSet<String>,
    ) -> bool {
        if rec_stack.contains(step_id) {
            return true;
        }

        if visited.contains(step_id) {
            return false;
        }

        visited.insert(step_id.to_string());
        rec_stack.insert(step_id.to_string());

        if let Some(step) = self.steps.iter().find(|s| s.id == step_id) {
            for dep in &step.depends_on {
                if self.has_cycle(dep, visited, rec_stack) {
                    return true;
                }
            }
        }

        rec_stack.remove(step_id);
        false
    }

    /// Get execution order (topologically sorted).
    pub fn execution_order(&self) -> Vec<&PlanStep> {
        let mut result = Vec::new();
        let mut in_degree: HashMap<&str, usize> = HashMap::new();
        let mut adj: HashMap<&str, Vec<&str>> = HashMap::new();

        // Initialize
        for step in &self.steps {
            in_degree.insert(&step.id, step.depends_on.len());
            for dep in &step.depends_on {
                adj.entry(dep.as_str()).or_default().push(&step.id);
            }
        }

        // Find all steps with no dependencies
        let mut queue: Vec<&str> = self
            .steps
            .iter()
            .filter(|s| s.depends_on.is_empty())
            .map(|s| s.id.as_str())
            .collect();

        while let Some(step_id) = queue.pop() {
            if let Some(step) = self.steps.iter().find(|s| s.id == step_id) {
                result.push(step);
            }

            if let Some(dependents) = adj.get(step_id) {
                for dependent in dependents {
                    if let Some(degree) = in_degree.get_mut(dependent) {
                        *degree -= 1;
                        if *degree == 0 {
                            queue.push(dependent);
                        }
                    }
                }
            }
        }

        result
    }

    /// Get required skills.
    pub fn required_skills(&self) -> Vec<&str> {
        let mut skills: Vec<&str> = self.steps.iter().map(|s| s.skill.as_str()).collect();
        skills.sort();
        skills.dedup();
        skills
    }
}

/// Result of a plan step execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StepResult {
    /// Step ID.
    pub step_id: String,

    /// Whether the step succeeded.
    pub success: bool,

    /// Step output.
    pub output: Option<serde_json::Value>,

    /// Error message if failed.
    pub error: Option<String>,

    /// Execution duration.
    pub duration_secs: f64,

    /// Number of retries.
    pub retries: u32,
}

/// Result of a complete plan execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanResult {
    /// Plan ID.
    pub plan_id: PlanId,

    /// Final status.
    pub status: PlanStatus,

    /// Step results.
    pub step_results: Vec<StepResult>,

    /// Final state.
    pub final_state: HashMap<String, serde_json::Value>,

    /// Total duration.
    pub duration_secs: f64,

    /// Completion timestamp.
    pub completed_at: DateTime<Utc>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_plan_creation() {
        let plan = Plan::new("test_plan")
            .with_description("A test plan")
            .with_step(
                PlanStep::new("step1", "echo").with_input(serde_json::json!({"message": "hello"})),
            )
            .with_step(
                PlanStep::new("step2", "echo")
                    .with_input(serde_json::json!({"message": "world"}))
                    .depends_on("step1"),
            );

        assert_eq!(plan.name, "test_plan");
        assert_eq!(plan.steps.len(), 2);
        assert!(plan.validate().is_ok());
    }

    #[test]
    fn test_plan_validation_empty() {
        let plan = Plan::new("empty");
        let errors = plan.validate().unwrap_err();
        assert!(errors.iter().any(|e| e.contains("at least one step")));
    }

    #[test]
    fn test_plan_validation_duplicate_ids() {
        let plan = Plan::new("test")
            .with_step(PlanStep::new("step1", "echo"))
            .with_step(PlanStep::new("step1", "echo"));

        let errors = plan.validate().unwrap_err();
        assert!(errors.iter().any(|e| e.contains("Duplicate step ID")));
    }

    #[test]
    fn test_plan_validation_invalid_dependency() {
        let plan =
            Plan::new("test").with_step(PlanStep::new("step1", "echo").depends_on("nonexistent"));

        let errors = plan.validate().unwrap_err();
        assert!(errors.iter().any(|e| e.contains("unknown step")));
    }

    #[test]
    fn test_plan_execution_order() {
        let plan = Plan::new("test")
            .with_step(PlanStep::new("c", "echo").depends_on("b"))
            .with_step(PlanStep::new("a", "echo"))
            .with_step(PlanStep::new("b", "echo").depends_on("a"));

        let order = plan.execution_order();
        let ids: Vec<&str> = order.iter().map(|s| s.id.as_str()).collect();

        // a must come before b, b before c
        assert!(ids.iter().position(|&x| x == "a") < ids.iter().position(|&x| x == "b"));
        assert!(ids.iter().position(|&x| x == "b") < ids.iter().position(|&x| x == "c"));
    }

    #[test]
    fn test_circular_dependency_detection() {
        let plan = Plan::new("test")
            .with_step(PlanStep::new("a", "echo").depends_on("c"))
            .with_step(PlanStep::new("b", "echo").depends_on("a"))
            .with_step(PlanStep::new("c", "echo").depends_on("b"));

        let errors = plan.validate().unwrap_err();
        assert!(errors.iter().any(|e| e.contains("Circular dependency")));
    }

    #[test]
    fn test_required_skills() {
        let plan = Plan::new("test")
            .with_step(PlanStep::new("1", "navigate"))
            .with_step(PlanStep::new("2", "pick"))
            .with_step(PlanStep::new("3", "navigate"));

        let skills = plan.required_skills();
        assert_eq!(skills, vec!["navigate", "pick"]);
    }
}
