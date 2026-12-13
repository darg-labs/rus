//! Wait skill for delays and testing.

use crate::error::SkillResult;
use crate::schema::{ParameterSchema, SkillSchema};
use crate::skill::{Skill, SkillContext};
use crate::types::{SafetyLevel, SkillMetadata};
use async_trait::async_trait;
use std::time::Duration;

/// A skill that waits for a specified duration.
///
/// Useful for testing timeouts, cancellation, and plan timing.
pub struct WaitSkill;

#[async_trait]
impl Skill for WaitSkill {
    fn metadata(&self) -> SkillMetadata {
        SkillMetadata::new("wait", "Wait for a specified duration")
            .with_safety_level(SafetyLevel::ReadOnly)
            .with_category("testing")
            .with_tags(vec!["test".to_string(), "timing".to_string()])
            .with_feedback(true)
            .with_cancellable(true)
    }

    fn schema(&self) -> SkillSchema {
        SkillSchema::new("wait", "Wait for a specified duration")
            .with_input(
                ParameterSchema::number("duration_secs", "Duration to wait in seconds")
                    .with_minimum(0.0)
                    .with_maximum(3600.0)
                    .with_default(serde_json::json!(1.0)),
            )
            .with_input(
                ParameterSchema::integer("progress_updates", "Number of progress updates to send")
                    .optional()
                    .with_default(serde_json::json!(10))
                    .with_minimum(1.0)
                    .with_maximum(100.0),
            )
    }

    async fn execute(&self, ctx: SkillContext, input: serde_json::Value) -> SkillResult {
        let duration_secs = input
            .get("duration_secs")
            .and_then(|v| v.as_f64())
            .unwrap_or(1.0);

        let progress_updates = input
            .get("progress_updates")
            .and_then(|v| v.as_u64())
            .unwrap_or(10) as u32;

        let total_duration = Duration::from_secs_f64(duration_secs);
        let interval = total_duration / progress_updates;

        ctx.publish_progress(0.0, Some("Starting wait"));

        for i in 1..=progress_updates {
            // Check for cancellation
            if ctx.is_cancelled() {
                return Err(crate::error::SkillError::Cancelled);
            }

            tokio::time::sleep(interval).await;

            let progress = i as f64 / progress_updates as f64;
            ctx.publish_progress(
                progress,
                Some(&format!("Waiting... {:.0}%", progress * 100.0)),
            );
        }

        Ok(serde_json::json!({
            "waited_secs": duration_secs,
            "completed": true,
            "execution_id": ctx.id.to_string()
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ExecutionOptions;

    #[tokio::test]
    async fn test_wait_short() {
        let skill = WaitSkill;
        let ctx = SkillContext::new(ExecutionOptions::default());

        let result = skill
            .execute(
                ctx,
                serde_json::json!({"duration_secs": 0.1, "progress_updates": 2}),
            )
            .await
            .unwrap();

        assert_eq!(result["completed"], true);
    }

    #[tokio::test]
    async fn test_wait_cancellation() {
        let skill = WaitSkill;
        let ctx = SkillContext::new(ExecutionOptions::default());

        // Cancel immediately
        ctx.cancel();

        let result = skill
            .execute(ctx, serde_json::json!({"duration_secs": 10.0}))
            .await;

        assert!(matches!(result, Err(crate::error::SkillError::Cancelled)));
    }

    #[tokio::test]
    async fn test_wait_feedback() {
        let skill = WaitSkill;
        let ctx = SkillContext::new(ExecutionOptions::default());
        let mut rx = ctx.subscribe_feedback();

        let ctx_clone = ctx.clone();
        let handle = tokio::spawn(async move {
            skill
                .execute(
                    ctx_clone,
                    serde_json::json!({"duration_secs": 0.1, "progress_updates": 3}),
                )
                .await
        });

        // Collect feedback
        let mut feedbacks = Vec::new();
        for _ in 0..4 {
            if let Ok(fb) = tokio::time::timeout(Duration::from_millis(200), rx.recv()).await {
                if let Ok(fb) = fb {
                    feedbacks.push(fb);
                }
            }
        }

        let _ = handle.await;
        assert!(!feedbacks.is_empty());
    }

    #[test]
    fn test_wait_metadata() {
        let skill = WaitSkill;
        let meta = skill.metadata();

        assert_eq!(meta.name, "wait");
        assert!(meta.has_feedback);
        assert!(meta.cancellable);
    }
}
