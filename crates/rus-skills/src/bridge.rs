//! Bridge between skills and ROS 2 actions.
//!
//! Exposes skills as ROS 2 actions so they can be invoked via the ROS 2 action interface.

use crate::error::SkillError;
use crate::manager::SkillManager;
use crate::skill::BoxedSkill;
use crate::types::ExecutionOptions;
use rus_ros2::action::{ActionConfig, ActionHandler, ActionManager, GoalHandle, GoalPolicy};
use rus_ros2::Ros2Result;
use std::sync::Arc;
use tracing::{debug, info};

/// Bridge for exposing skills as ROS 2 actions.
pub struct SkillBridge {
    /// Skill manager.
    skill_manager: Arc<SkillManager>,

    /// Action manager.
    action_manager: Arc<ActionManager>,
}

impl SkillBridge {
    /// Create a new skill bridge.
    pub fn new(skill_manager: Arc<SkillManager>) -> Self {
        Self {
            skill_manager,
            action_manager: Arc::new(ActionManager::new()),
        }
    }

    /// Get the action manager.
    pub fn action_manager(&self) -> Arc<ActionManager> {
        self.action_manager.clone()
    }

    /// Register a skill as a ROS 2 action.
    pub fn register_skill(&self, skill_name: &str) -> Result<(), SkillError> {
        let skill = self
            .skill_manager
            .get(skill_name)
            .ok_or_else(|| SkillError::NotFound(skill_name.to_string()))?;

        let metadata = skill.metadata();
        let ros_action = metadata
            .ros_action
            .clone()
            .unwrap_or_else(|| format!("/{}", skill_name.replace('_', "/")));

        let ros_type = format!("rus_skills/action/{}", to_pascal_case(skill_name));

        info!(
            skill = %skill_name,
            action = %ros_action,
            "Registering skill as ROS 2 action"
        );

        let handler = SkillActionHandler {
            skill_manager: self.skill_manager.clone(),
            skill_name: skill_name.to_string(),
        };

        let config =
            ActionConfig::new(skill_name, &ros_action, &ros_type).with_policy(GoalPolicy::Preempt);

        self.action_manager
            .register(config, Arc::new(handler))
            .map_err(|e| SkillError::Internal(e.to_string()))?;

        Ok(())
    }

    /// Register all skills as ROS 2 actions.
    pub fn register_all(&self) -> Result<(), SkillError> {
        for skill_name in self.skill_manager.list() {
            self.register_skill(&skill_name)?;
        }
        Ok(())
    }

    /// Unregister a skill action.
    pub fn unregister_skill(&self, skill_name: &str) {
        let skill = self.skill_manager.get(skill_name);
        if let Some(s) = skill {
            let metadata = s.metadata();
            let ros_action = metadata
                .ros_action
                .clone()
                .unwrap_or_else(|| format!("/{}", skill_name.replace('_', "/")));

            self.action_manager.unregister(&ros_action);
        }
    }

    /// List registered action names.
    pub fn list_actions(&self) -> Vec<String> {
        self.action_manager.list()
    }
}

/// Action handler that wraps a skill.
struct SkillActionHandler {
    skill_manager: Arc<SkillManager>,
    skill_name: String,
}

#[async_trait::async_trait]
impl ActionHandler for SkillActionHandler {
    fn goal_type(&self) -> &'static str {
        "SkillGoal"
    }

    fn feedback_type(&self) -> &'static str {
        "SkillFeedback"
    }

    fn result_type(&self) -> &'static str {
        "SkillResult"
    }

    async fn execute(&self, goal_handle: GoalHandle) -> Ros2Result<serde_json::Value> {
        debug!(
            skill = %self.skill_name,
            goal_id = %goal_handle.id,
            "Executing skill via ROS action"
        );

        // Subscribe to cancellation
        let cancel_token = goal_handle.cancel_token().clone();

        // Create execution options with timeout
        let options = ExecutionOptions::default();

        // Invoke the skill
        let handle = self
            .skill_manager
            .invoke(&self.skill_name, goal_handle.goal.clone(), options)
            .await
            .map_err(|e| rus_ros2::Ros2Error::ActionCreationFailed(e.to_string()))?;

        // Forward feedback
        let mut feedback_rx = handle.subscribe_feedback();
        let goal_handle_clone = goal_handle.clone();
        tokio::spawn(async move {
            while let Ok(feedback) = feedback_rx.recv().await {
                goal_handle_clone.publish_feedback(feedback);
            }
        });

        // Wait for completion, checking for cancellation
        tokio::select! {
            result = handle.wait() => {
                match result {
                    Ok(output) => {
                        debug!(skill = %self.skill_name, "Skill completed successfully");
                        Ok(output)
                    }
                    Err(e) => {
                        debug!(skill = %self.skill_name, error = %e, "Skill failed");
                        Err(rus_ros2::Ros2Error::ActionCreationFailed(e.to_string()))
                    }
                }
            }
            _ = cancel_token.cancelled() => {
                debug!(skill = %self.skill_name, "Skill cancelled via ROS action");
                Err(rus_ros2::Ros2Error::ActionCreationFailed("Cancelled".to_string()))
            }
        }
    }

    fn should_accept(&self, _goal: &serde_json::Value) -> bool {
        // Could add validation here
        true
    }
}

/// Convert snake_case to PascalCase.
fn to_pascal_case(s: &str) -> String {
    s.split('_')
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                None => String::new(),
                Some(first) => first.to_uppercase().chain(chars).collect(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{ParameterSchema, SkillSchema};
    use crate::skill::{Skill, SkillContext};
    use crate::types::SkillMetadata;

    struct TestSkill;

    #[async_trait::async_trait]
    impl Skill for TestSkill {
        fn metadata(&self) -> SkillMetadata {
            SkillMetadata::new("test_skill", "A test skill").with_ros_action("/test_skill/execute")
        }

        fn schema(&self) -> SkillSchema {
            SkillSchema::new("test_skill", "A test skill")
                .with_input(ParameterSchema::string("input", "Input value").optional())
        }

        async fn execute(
            &self,
            _ctx: SkillContext,
            input: serde_json::Value,
        ) -> crate::SkillResult {
            Ok(serde_json::json!({
                "received": input.get("input").cloned().unwrap_or(serde_json::json!("none"))
            }))
        }
    }

    #[test]
    fn test_pascal_case() {
        assert_eq!(to_pascal_case("navigate_to"), "NavigateTo");
        assert_eq!(to_pascal_case("pick"), "Pick");
        assert_eq!(to_pascal_case("set_led_color"), "SetLedColor");
    }

    #[tokio::test]
    async fn test_bridge_registration() {
        let manager = Arc::new(SkillManager::new().without_authorization());
        manager.register(TestSkill).unwrap();

        let bridge = SkillBridge::new(manager);
        bridge.register_skill("test_skill").unwrap();

        assert!(bridge
            .list_actions()
            .contains(&"/test_skill/execute".to_string()));
    }

    #[tokio::test]
    async fn test_bridge_register_all() {
        let manager = Arc::new(SkillManager::new().without_authorization());
        manager.register(TestSkill).unwrap();

        let bridge = SkillBridge::new(manager);
        bridge.register_all().unwrap();

        assert!(!bridge.list_actions().is_empty());
    }
}
