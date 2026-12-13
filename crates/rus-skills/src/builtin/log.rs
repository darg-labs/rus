//! Log skill for debugging and testing.

use crate::error::SkillResult;
use crate::schema::{ParameterSchema, ParameterType, SkillSchema};
use crate::skill::{Skill, SkillContext};
use crate::types::{SafetyLevel, SkillMetadata};
use async_trait::async_trait;
use tracing::{debug, error, info, warn};

/// A skill that logs a message at a specified level.
///
/// Useful for debugging plans and testing the skill system.
pub struct LogSkill;

#[async_trait]
impl Skill for LogSkill {
    fn metadata(&self) -> SkillMetadata {
        SkillMetadata::new("log", "Log a message at a specified level")
            .with_safety_level(SafetyLevel::ReadOnly)
            .with_category("testing")
            .with_tags(vec![
                "test".to_string(),
                "debug".to_string(),
                "logging".to_string(),
            ])
    }

    fn schema(&self) -> SkillSchema {
        SkillSchema::new("log", "Log a message at a specified level")
            .with_input(ParameterSchema::string("message", "Message to log"))
            .with_input(
                ParameterSchema::enumeration(
                    "level",
                    "Log level",
                    vec![
                        "debug".to_string(),
                        "info".to_string(),
                        "warn".to_string(),
                        "error".to_string(),
                    ],
                )
                .optional()
                .with_default(serde_json::json!("info")),
            )
            .with_input(
                ParameterSchema::string("context", "Additional context for the log").optional(),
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
            .ok_or_else(|| {
                crate::error::SkillError::InvalidInput("message is required".to_string())
            })?;

        let level = input
            .get("level")
            .and_then(|v| v.as_str())
            .unwrap_or("info");

        let context = input
            .get("context")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());

        match level {
            "debug" => {
                if let Some(ctx_str) = &context {
                    debug!(skill = "log", context = %ctx_str, "{}", message);
                } else {
                    debug!(skill = "log", "{}", message);
                }
            }
            "info" => {
                if let Some(ctx_str) = &context {
                    info!(skill = "log", context = %ctx_str, "{}", message);
                } else {
                    info!(skill = "log", "{}", message);
                }
            }
            "warn" => {
                if let Some(ctx_str) = &context {
                    warn!(skill = "log", context = %ctx_str, "{}", message);
                } else {
                    warn!(skill = "log", "{}", message);
                }
            }
            "error" => {
                if let Some(ctx_str) = &context {
                    error!(skill = "log", context = %ctx_str, "{}", message);
                } else {
                    error!(skill = "log", "{}", message);
                }
            }
            _ => {
                if let Some(ctx_str) = &context {
                    info!(skill = "log", context = %ctx_str, "{}", message);
                } else {
                    info!(skill = "log", "{}", message);
                }
            }
        }

        Ok(serde_json::json!({
            "logged": true,
            "message": message,
            "level": level,
            "context": context,
            "execution_id": ctx.id.to_string()
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ExecutionOptions;

    #[tokio::test]
    async fn test_log_info() {
        let skill = LogSkill;
        let ctx = SkillContext::new(ExecutionOptions::default());

        let result = skill
            .execute(ctx, serde_json::json!({"message": "Test message"}))
            .await
            .unwrap();

        assert_eq!(result["logged"], true);
        assert_eq!(result["message"], "Test message");
        assert_eq!(result["level"], "info");
    }

    #[tokio::test]
    async fn test_log_with_level() {
        let skill = LogSkill;
        let ctx = SkillContext::new(ExecutionOptions::default());

        let result = skill
            .execute(
                ctx,
                serde_json::json!({"message": "Debug message", "level": "debug"}),
            )
            .await
            .unwrap();

        assert_eq!(result["level"], "debug");
    }

    #[tokio::test]
    async fn test_log_with_context() {
        let skill = LogSkill;
        let ctx = SkillContext::new(ExecutionOptions::default());

        let result = skill
            .execute(
                ctx,
                serde_json::json!({
                    "message": "Test",
                    "level": "warn",
                    "context": "test_context"
                }),
            )
            .await
            .unwrap();

        assert_eq!(result["context"], "test_context");
    }

    #[tokio::test]
    async fn test_log_missing_message() {
        let skill = LogSkill;
        let ctx = SkillContext::new(ExecutionOptions::default());

        let result = skill.execute(ctx, serde_json::json!({})).await;

        assert!(matches!(
            result,
            Err(crate::error::SkillError::InvalidInput(_))
        ));
    }

    #[test]
    fn test_log_metadata() {
        let skill = LogSkill;
        let meta = skill.metadata();

        assert_eq!(meta.name, "log");
        assert_eq!(meta.safety_level, SafetyLevel::ReadOnly);
    }
}
