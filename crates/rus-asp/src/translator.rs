//! Translator for converting answer sets to executable plans.
//!
//! Bridges between ASP answer sets and the rus-skills plan format.

use crate::domain::Domain;
use crate::error::{AspError, AspResult};
use crate::parser::{AnswerSet, Atom};
use crate::problem::PlanningProblem;
use rus_skills::plan::{Plan, PlanStep, Postcondition, Precondition};
use rus_skills::types::SafetyLevel;
use std::collections::HashMap;
use tracing::{debug, warn};

/// Translator for converting answer sets to plans.
pub struct PlanTranslator {
    /// Mapping from action names to skill names.
    action_to_skill: HashMap<String, String>,

    /// Default safety level for generated steps.
    default_safety_level: SafetyLevel,

    /// Whether to include state assertions as postconditions.
    include_state_assertions: bool,
}

impl PlanTranslator {
    /// Create a new translator.
    pub fn new() -> Self {
        Self {
            action_to_skill: HashMap::new(),
            default_safety_level: SafetyLevel::LowRisk,
            include_state_assertions: false,
        }
    }

    /// Add an action-to-skill mapping.
    pub fn with_mapping(mut self, action: impl Into<String>, skill: impl Into<String>) -> Self {
        self.action_to_skill.insert(action.into(), skill.into());
        self
    }

    /// Add multiple mappings.
    pub fn with_mappings(mut self, mappings: HashMap<String, String>) -> Self {
        self.action_to_skill.extend(mappings);
        self
    }

    /// Set default safety level.
    pub fn with_safety_level(mut self, level: SafetyLevel) -> Self {
        self.default_safety_level = level;
        self
    }

    /// Enable state assertions.
    pub fn with_state_assertions(mut self, include: bool) -> Self {
        self.include_state_assertions = include;
        self
    }

    /// Translate an answer set to a plan.
    pub fn translate(
        &self,
        answer_set: &AnswerSet,
        problem: &PlanningProblem,
        domain: Option<&Domain>,
    ) -> AspResult<Plan> {
        let actions = answer_set.actions_by_time();

        if actions.is_empty() {
            return Err(AspError::translation_error("No actions in answer set"));
        }

        debug!(actions = actions.len(), "Translating answer set to plan");

        // Create plan
        let mut plan = Plan::new(&problem.name)
            .with_description(
                problem
                    .description
                    .clone()
                    .unwrap_or_else(|| "Generated from ASP solution".to_string()),
            )
            .with_safety_level(self.default_safety_level);

        // Track previous step ID for dependencies
        let mut prev_step_id: Option<String> = None;

        // Convert each action to a plan step
        for (idx, action) in actions.iter().enumerate() {
            let step = self.action_to_step(action, idx, domain, answer_set)?;

            // Add dependency on previous step if exists
            let step = if let Some(ref prev_id) = prev_step_id {
                step.depends_on(prev_id.clone())
            } else {
                step
            };

            prev_step_id = Some(step.id.clone());
            plan = plan.with_step(step);
        }

        // Add initial state to plan
        for state in &problem.initial_state {
            if !state.negated {
                plan = plan.with_initial_state(&state.predicate, serde_json::Value::Bool(true));
            }
        }

        // Validate the generated plan
        plan.validate().map_err(|errors| {
            AspError::translation_error(format!("Generated plan is invalid: {:?}", errors))
        })?;

        Ok(plan)
    }

    /// Convert an action atom to a plan step.
    fn action_to_step(
        &self,
        action: &Atom,
        idx: usize,
        domain: Option<&Domain>,
        answer_set: &AnswerSet,
    ) -> AspResult<PlanStep> {
        // Extract action name and arguments
        let (action_name, action_args) = self.parse_action(action)?;

        // Map to skill name
        let skill_name = self
            .action_to_skill
            .get(&action_name)
            .cloned()
            .unwrap_or_else(|| action_name.clone());

        // Create step ID
        let step_id = format!("step_{}", idx);

        // Build input parameters
        let input = self.build_input(&action_name, &action_args, domain)?;

        // Create step
        let mut step = PlanStep::new(&step_id, &skill_name)
            .with_description(format!("Execute {}", action_name))
            .with_input(input);

        // Add state assertions as postconditions if enabled
        if self.include_state_assertions {
            if let Some(time_step) = action.time_step() {
                let next_state = answer_set.state_at(time_step + 1);
                for state_atom in next_state {
                    if let Some(fluent) = state_atom.arguments.first() {
                        step = step.with_postcondition(Postcondition::Assert {
                            condition: Precondition::Expression {
                                expr: fluent.clone(),
                            },
                            message: format!("Expected state: {}", fluent),
                        });
                    }
                }
            }
        }

        Ok(step)
    }

    /// Parse action atom into name and arguments.
    fn parse_action(&self, action: &Atom) -> AspResult<(String, Vec<String>)> {
        if action.arguments.is_empty() {
            return Err(AspError::translation_error(
                "Action has no arguments (expected at least time step)",
            ));
        }

        // First argument is the action term, last is time step
        let action_term = &action.arguments[0];

        // Parse action term (could be "move" or "move(a,b)")
        if let Some(paren_start) = action_term.find('(') {
            let name = action_term[..paren_start].to_string();
            let args_str = &action_term[paren_start + 1..];
            let args_str = args_str.strip_suffix(')').unwrap_or(args_str);

            let args: Vec<String> = args_str.split(',').map(|s| s.trim().to_string()).collect();

            Ok((name, args))
        } else {
            Ok((action_term.clone(), Vec::new()))
        }
    }

    /// Build input JSON from action arguments.
    fn build_input(
        &self,
        action_name: &str,
        args: &[String],
        domain: Option<&Domain>,
    ) -> AspResult<serde_json::Value> {
        // Try to get parameter names from domain
        let param_names: Option<Vec<String>> = if let Some(domain) = domain {
            domain
                .get_action(action_name)
                .map(|a| a.parameters.iter().map(|p| p.name.clone()).collect())
        } else {
            None
        };

        // Build input object
        let mut input = serde_json::Map::new();

        if let Some(names) = param_names {
            // Use parameter names from domain
            for (i, arg) in args.iter().enumerate() {
                if i < names.len() {
                    input.insert(names[i].clone(), serde_json::Value::String(arg.clone()));
                } else {
                    input.insert(format!("arg{}", i), serde_json::Value::String(arg.clone()));
                }
            }
        } else {
            // Use generic names
            for (i, arg) in args.iter().enumerate() {
                input.insert(format!("arg{}", i), serde_json::Value::String(arg.clone()));
            }
        }

        Ok(serde_json::Value::Object(input))
    }

    /// Translate multiple answer sets to plans.
    pub fn translate_all(
        &self,
        answer_sets: &[AnswerSet],
        problem: &PlanningProblem,
        domain: Option<&Domain>,
    ) -> Vec<AspResult<Plan>> {
        answer_sets
            .iter()
            .map(|as_| self.translate(as_, problem, domain))
            .collect()
    }

    /// Create default mappings for common robot actions.
    pub fn with_robot_defaults(mut self) -> Self {
        self.action_to_skill.extend([
            ("move".to_string(), "navigate_to".to_string()),
            ("goto".to_string(), "navigate_to".to_string()),
            ("navigate".to_string(), "navigate_to".to_string()),
            ("pick".to_string(), "pick_object".to_string()),
            ("pickup".to_string(), "pick_object".to_string()),
            ("grasp".to_string(), "pick_object".to_string()),
            ("place".to_string(), "place_object".to_string()),
            ("drop".to_string(), "place_object".to_string()),
            ("putdown".to_string(), "place_object".to_string()),
            ("say".to_string(), "speak".to_string()),
            ("speak".to_string(), "speak".to_string()),
            ("wait".to_string(), "wait".to_string()),
            ("look".to_string(), "look_at".to_string()),
            ("open".to_string(), "open_door".to_string()),
            ("close".to_string(), "close_door".to_string()),
        ]);
        self
    }
}

impl Default for PlanTranslator {
    fn default() -> Self {
        Self::new()
    }
}

/// Summary of a translated plan.
#[derive(Debug, Clone)]
pub struct PlanSummary {
    /// Plan name.
    pub name: String,

    /// Number of steps.
    pub steps: usize,

    /// Skills used.
    pub skills: Vec<String>,

    /// Estimated duration (if available).
    pub estimated_duration: Option<std::time::Duration>,

    /// Safety level.
    pub safety_level: SafetyLevel,
}

impl PlanSummary {
    /// Create summary from a plan.
    pub fn from_plan(plan: &Plan) -> Self {
        let skills: Vec<String> = plan
            .required_skills()
            .iter()
            .map(|s| s.to_string())
            .collect();

        Self {
            name: plan.name.clone(),
            steps: plan.steps.len(),
            skills,
            estimated_duration: None,
            safety_level: plan.safety_level,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create_test_answer_set() -> AnswerSet {
        let atoms = vec![
            Atom::new("occurs", vec!["move(kitchen)".into(), "0".into()]),
            Atom::new("occurs", vec!["pick(cup)".into(), "1".into()]),
            Atom::new("occurs", vec!["move(living_room)".into(), "2".into()]),
            Atom::new("holds", vec!["at(robot, kitchen)".into(), "1".into()]),
            Atom::new("holds", vec!["holding(cup)".into(), "2".into()]),
        ];
        AnswerSet::new(1, atoms)
    }

    fn create_test_problem() -> PlanningProblem {
        PlanningProblem::new("test_plan")
            .with_initial_state("at(robot, start)")
            .with_goal("holding(cup)")
    }

    #[test]
    fn test_translator_creation() {
        let translator = PlanTranslator::new();
        assert!(translator.action_to_skill.is_empty());
    }

    #[test]
    fn test_translator_with_mappings() {
        let translator = PlanTranslator::new()
            .with_mapping("move", "navigate_to")
            .with_mapping("pick", "pick_object");

        assert_eq!(
            translator.action_to_skill.get("move"),
            Some(&"navigate_to".to_string())
        );
        assert_eq!(
            translator.action_to_skill.get("pick"),
            Some(&"pick_object".to_string())
        );
    }

    #[test]
    fn test_translate_answer_set() {
        let translator = PlanTranslator::new()
            .with_mapping("move", "navigate_to")
            .with_mapping("pick", "pick_object");

        let answer_set = create_test_answer_set();
        let problem = create_test_problem();

        let plan = translator.translate(&answer_set, &problem, None).unwrap();

        assert_eq!(plan.name, "test_plan");
        assert_eq!(plan.steps.len(), 3);

        // Check skills
        assert_eq!(plan.steps[0].skill, "navigate_to");
        assert_eq!(plan.steps[1].skill, "pick_object");
        assert_eq!(plan.steps[2].skill, "navigate_to");

        // Check dependencies
        assert!(plan.steps[1].depends_on.contains(&"step_0".to_string()));
        assert!(plan.steps[2].depends_on.contains(&"step_1".to_string()));
    }

    #[test]
    fn test_robot_defaults() {
        let translator = PlanTranslator::new().with_robot_defaults();

        assert_eq!(
            translator.action_to_skill.get("move"),
            Some(&"navigate_to".to_string())
        );
        assert_eq!(
            translator.action_to_skill.get("pickup"),
            Some(&"pick_object".to_string())
        );
        assert_eq!(
            translator.action_to_skill.get("say"),
            Some(&"speak".to_string())
        );
    }

    #[test]
    fn test_parse_action_simple() {
        let translator = PlanTranslator::new();
        let atom = Atom::new("occurs", vec!["wait".into(), "0".into()]);

        let (name, args) = translator.parse_action(&atom).unwrap();
        assert_eq!(name, "wait");
        assert!(args.is_empty());
    }

    #[test]
    fn test_parse_action_with_args() {
        let translator = PlanTranslator::new();
        let atom = Atom::new("occurs", vec!["move(kitchen, bedroom)".into(), "0".into()]);

        let (name, args) = translator.parse_action(&atom).unwrap();
        assert_eq!(name, "move");
        assert_eq!(args, vec!["kitchen", "bedroom"]);
    }

    #[test]
    fn test_build_input() {
        let translator = PlanTranslator::new();
        let args = vec!["kitchen".to_string(), "bedroom".to_string()];

        let input = translator.build_input("move", &args, None).unwrap();

        assert!(input.is_object());
        let obj = input.as_object().unwrap();
        assert_eq!(obj.get("arg0").unwrap(), "kitchen");
        assert_eq!(obj.get("arg1").unwrap(), "bedroom");
    }

    #[test]
    fn test_plan_summary() {
        let translator = PlanTranslator::new().with_robot_defaults();
        let answer_set = create_test_answer_set();
        let problem = create_test_problem();

        let plan = translator.translate(&answer_set, &problem, None).unwrap();
        let summary = PlanSummary::from_plan(&plan);

        assert_eq!(summary.name, "test_plan");
        assert_eq!(summary.steps, 3);
        assert!(!summary.skills.is_empty());
    }

    #[test]
    fn test_empty_answer_set_error() {
        let translator = PlanTranslator::new();
        let answer_set = AnswerSet::new(1, vec![]);
        let problem = create_test_problem();

        let result = translator.translate(&answer_set, &problem, None);
        assert!(result.is_err());
    }
}
