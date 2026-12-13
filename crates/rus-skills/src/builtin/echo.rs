//! Echo skill for testing.

use crate::error::SkillResult;
use crate::schema::{ParameterSchema, SkillSchema};
use crate::skill::{Skill, SkillContext};
use crate::types::{SafetyLevel, SkillMetadata};
use async_trait::async_trait;

/// A simple echo skill that returns its input.
///
/// This is useful for testing the skill system and plan execution.
pub struct EchoSkill;

#[async_trait]
impl Skill for EchoSkill {
    fn metadata(&self) -> SkillMetadata {
        SkillMetadata::new("echo", "Echo the input back as output")
            .with_safety_level(SafetyLevel::ReadOnly)
            .with_category("testing")
            .with_tags(vec!["test".to_string(), "debug".to_string()])
    }

    fn schema(&self) -> SkillSchema {
        SkillSchema::new("echo", "Echo the input back as output")
            .with_input(
                ParameterSchema::string("message", "Message to echo")
                    .optional()
                    .with_default(serde_json::json!("Hello, World!")),
            )
            .with_input(
                ParameterSchema::boolean("uppercase", "Convert to uppercase")
                    .optional()
                    .with_default(serde_json::json!(false)),
            )
    }

    async fn execute(&self, ctx: SkillContext, input: serde_json::Value) -> SkillResult {
        // Check for cancellation
        if ctx.is_cancelled() {
            return Err(crate::error::SkillError::Cancelled);
        }

        let message = input
            .get("message")
            .and_then(|v| v.as_str())
            .unwrap_or("Hello, World!");

        let uppercase = input
            .get("uppercase")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        let output = if uppercase {
            message.to_uppercase()
        } else {
            message.to_string()
        };

        Ok(serde_json::json!({
            "echoed": output,
            "original": message,
            "uppercase": uppercase,
            "execution_id": ctx.id.to_string()
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ExecutionOptions;

    #[tokio::test]
    async fn test_echo_default() {
        let skill = EchoSkill;
        let ctx = SkillContext::new(ExecutionOptions::default());

        let result = skill.execute(ctx, serde_json::json!({})).await.unwrap();
        assert_eq!(result["echoed"], "Hello, World!");
    }

    #[tokio::test]
    async fn test_echo_custom_message() {
        let skill = EchoSkill;
        let ctx = SkillContext::new(ExecutionOptions::default());

        let result = skill
            .execute(ctx, serde_json::json!({"message": "Test"}))
            .await
            .unwrap();
        assert_eq!(result["echoed"], "Test");
    }

    #[tokio::test]
    async fn test_echo_uppercase() {
        let skill = EchoSkill;
        let ctx = SkillContext::new(ExecutionOptions::default());

        let result = skill
            .execute(
                ctx,
                serde_json::json!({"message": "hello", "uppercase": true}),
            )
            .await
            .unwrap();
        assert_eq!(result["echoed"], "HELLO");
    }

    #[test]
    fn test_echo_metadata() {
        let skill = EchoSkill;
        let meta = skill.metadata();

        assert_eq!(meta.name, "echo");
        assert_eq!(meta.safety_level, SafetyLevel::ReadOnly);
    }
}
