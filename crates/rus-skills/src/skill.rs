//! Core Skill trait definition.

use crate::error::SkillResult;
use crate::schema::SkillSchema;
use crate::types::{ExecutionOptions, SafetyLevel, SkillId, SkillMetadata};
use async_trait::async_trait;
use std::sync::Arc;
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;

/// Context provided to skill execution.
#[derive(Clone)]
pub struct SkillContext {
    /// Unique ID for this invocation.
    pub id: SkillId,

    /// Cancellation token for cooperative cancellation.
    pub cancel_token: CancellationToken,

    /// Channel for publishing feedback.
    feedback_tx: broadcast::Sender<serde_json::Value>,

    /// Execution options.
    pub options: ExecutionOptions,

    /// Start time of execution.
    pub start_time: std::time::Instant,
}

impl SkillContext {
    /// Create a new skill context.
    pub fn new(options: ExecutionOptions) -> Self {
        let (feedback_tx, _) = broadcast::channel(16);
        Self {
            id: uuid::Uuid::new_v4(),
            cancel_token: CancellationToken::new(),
            feedback_tx,
            options,
            start_time: std::time::Instant::now(),
        }
    }

    /// Create context with a specific ID.
    pub fn with_id(mut self, id: SkillId) -> Self {
        self.id = id;
        self
    }

    /// Check if cancellation has been requested.
    pub fn is_cancelled(&self) -> bool {
        self.cancel_token.is_cancelled()
    }

    /// Get a clone of the cancellation token.
    pub fn cancellation_token(&self) -> CancellationToken {
        self.cancel_token.clone()
    }

    /// Publish feedback to subscribers.
    pub fn publish_feedback(&self, feedback: serde_json::Value) {
        let _ = self.feedback_tx.send(feedback);
    }

    /// Publish progress feedback (0.0 to 1.0).
    pub fn publish_progress(&self, progress: f64, message: Option<&str>) {
        let mut feedback = serde_json::json!({
            "progress": progress.clamp(0.0, 1.0),
        });
        if let Some(msg) = message {
            feedback["message"] = serde_json::json!(msg);
        }
        self.publish_feedback(feedback);
    }

    /// Subscribe to feedback updates.
    pub fn subscribe_feedback(&self) -> broadcast::Receiver<serde_json::Value> {
        self.feedback_tx.subscribe()
    }

    /// Get elapsed time since start.
    pub fn elapsed(&self) -> std::time::Duration {
        self.start_time.elapsed()
    }

    /// Check if execution has exceeded timeout.
    pub fn is_timed_out(&self) -> bool {
        if let Some(timeout) = self.options.timeout {
            self.elapsed() > timeout
        } else {
            false
        }
    }

    /// Request cancellation.
    pub fn cancel(&self) {
        self.cancel_token.cancel();
    }
}

impl std::fmt::Debug for SkillContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SkillContext")
            .field("id", &self.id)
            .field("cancelled", &self.is_cancelled())
            .field("elapsed", &self.elapsed())
            .finish()
    }
}

/// Core trait for implementing robot skills.
///
/// A skill represents a discrete capability that the robot can perform,
/// such as navigating to a location, picking up an object, or speaking.
///
/// # Example
///
/// ```ignore
/// use rus_skills::{Skill, SkillContext, SkillResult, SkillSchema, SkillMetadata, SafetyLevel};
///
/// struct SpeakSkill;
///
/// #[async_trait::async_trait]
/// impl Skill for SpeakSkill {
///     fn metadata(&self) -> SkillMetadata {
///         SkillMetadata::new("speak", "Speak a message using text-to-speech")
///             .with_safety_level(SafetyLevel::LowRisk)
///     }
///
///     fn schema(&self) -> SkillSchema {
///         SkillSchema::new("speak", "Speak a message")
///             .with_input(ParameterSchema::string("text", "The text to speak"))
///     }
///
///     async fn execute(&self, ctx: SkillContext, input: serde_json::Value) -> SkillResult {
///         let text = input["text"].as_str().unwrap_or("Hello");
///         // Perform TTS...
///         Ok(serde_json::json!({"spoken": true}))
///     }
/// }
/// ```
#[async_trait]
pub trait Skill: Send + Sync + 'static {
    /// Get skill metadata.
    fn metadata(&self) -> SkillMetadata;

    /// Get the skill schema for input validation and LLM tool generation.
    fn schema(&self) -> SkillSchema;

    /// Execute the skill with the given context and input.
    ///
    /// # Arguments
    /// * `ctx` - Execution context with cancellation, feedback, and options
    /// * `input` - JSON input parameters (validated against schema)
    ///
    /// # Returns
    /// JSON result on success, or SkillError on failure.
    async fn execute(&self, ctx: SkillContext, input: serde_json::Value) -> SkillResult;

    /// Get the skill name (convenience method).
    fn name(&self) -> String {
        self.metadata().name.clone()
    }

    /// Get the safety level (convenience method).
    fn safety_level(&self) -> SafetyLevel {
        self.metadata().safety_level
    }

    /// Validate input before execution.
    ///
    /// Default implementation uses the schema for validation.
    fn validate_input(&self, input: &serde_json::Value) -> Result<(), String> {
        self.schema().validate_input(input)
    }

    /// Check preconditions before execution.
    ///
    /// Override to implement custom precondition checks.
    async fn check_preconditions(&self, _input: &serde_json::Value) -> SkillResult<()> {
        Ok(())
    }

    /// Check postconditions after execution.
    ///
    /// Override to verify the skill achieved its goal.
    async fn check_postconditions(
        &self,
        _input: &serde_json::Value,
        _result: &serde_json::Value,
    ) -> SkillResult<()> {
        Ok(())
    }

    /// Cleanup after execution (success or failure).
    ///
    /// Override to perform any necessary cleanup.
    async fn cleanup(&self) -> SkillResult<()> {
        Ok(())
    }

    /// Check if the skill supports cancellation.
    fn is_cancellable(&self) -> bool {
        self.metadata().cancellable
    }

    /// Check if the skill provides feedback.
    fn has_feedback(&self) -> bool {
        self.metadata().has_feedback
    }
}

/// A boxed skill for dynamic dispatch.
pub type BoxedSkill = Arc<dyn Skill>;

/// Extension trait for skill collections.
pub trait SkillExt: Skill {
    /// Generate an LLM tool definition for this skill.
    fn to_tool_definition(&self) -> serde_json::Value {
        let mut tool = self.schema().to_tool_definition();

        // Add safety level hint
        if let Some(obj) = tool.as_object_mut() {
            obj.insert(
                "safety_level".to_string(),
                serde_json::json!(self.safety_level().to_string()),
            );
        }

        tool
    }
}

impl<T: Skill> SkillExt for T {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::ParameterSchema;

    struct TestSkill;

    #[async_trait]
    impl Skill for TestSkill {
        fn metadata(&self) -> SkillMetadata {
            SkillMetadata::new("test_skill", "A test skill")
                .with_safety_level(SafetyLevel::ReadOnly)
        }

        fn schema(&self) -> SkillSchema {
            SkillSchema::new("test_skill", "A test skill")
                .with_input(ParameterSchema::string("message", "Test message"))
        }

        async fn execute(&self, ctx: SkillContext, input: serde_json::Value) -> SkillResult {
            if ctx.is_cancelled() {
                return Err(crate::error::SkillError::Cancelled);
            }

            let message = input["message"].as_str().unwrap_or("default");
            Ok(serde_json::json!({
                "received": message,
                "id": ctx.id.to_string()
            }))
        }
    }

    #[tokio::test]
    async fn test_skill_execution() {
        let skill = TestSkill;
        let ctx = SkillContext::new(ExecutionOptions::default());
        let input = serde_json::json!({"message": "hello"});

        let result = skill.execute(ctx, input).await.unwrap();
        assert_eq!(result["received"], "hello");
    }

    #[tokio::test]
    async fn test_skill_cancellation() {
        let skill = TestSkill;
        let ctx = SkillContext::new(ExecutionOptions::default());
        ctx.cancel();

        let input = serde_json::json!({"message": "hello"});
        let result = skill.execute(ctx, input).await;

        assert!(matches!(result, Err(crate::error::SkillError::Cancelled)));
    }

    #[test]
    fn test_skill_metadata() {
        let skill = TestSkill;
        let meta = skill.metadata();

        assert_eq!(meta.name, "test_skill");
        assert_eq!(meta.safety_level, SafetyLevel::ReadOnly);
    }

    #[test]
    fn test_skill_validation() {
        let skill = TestSkill;

        // Valid input
        assert!(skill
            .validate_input(&serde_json::json!({"message": "test"}))
            .is_ok());

        // Missing required field
        assert!(skill.validate_input(&serde_json::json!({})).is_err());
    }

    #[test]
    fn test_context_feedback() {
        let ctx = SkillContext::new(ExecutionOptions::default());
        let mut rx = ctx.subscribe_feedback();

        ctx.publish_progress(0.5, Some("Halfway"));

        let feedback = rx.try_recv().unwrap();
        assert_eq!(feedback["progress"], 0.5);
        assert_eq!(feedback["message"], "Halfway");
    }
}
