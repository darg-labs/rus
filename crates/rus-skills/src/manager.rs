//! Skill manager for registration and invocation.

use crate::error::{SkillError, SkillResult};
use crate::handle::{SkillHandle, SkillHandleInner};
use crate::schema::SkillSchema;
use crate::skill::{BoxedSkill, Skill, SkillContext};
use crate::types::{ExecutionOptions, SafetyLevel, SkillMetadata};
use dashmap::DashMap;
use std::sync::Arc;
use std::time::Duration;
use tracing::{debug, error, info, warn};

/// Manager for skill registration and invocation.
pub struct SkillManager {
    /// Registered skills by name.
    skills: DashMap<String, BoxedSkill>,

    /// Default execution timeout.
    default_timeout: Duration,

    /// Whether to require authorization for critical skills.
    require_authorization: bool,

    /// Authorization callback.
    authorization_handler: Option<Arc<dyn AuthorizationHandler>>,
}

/// Handler for authorization checks.
#[async_trait::async_trait]
pub trait AuthorizationHandler: Send + Sync {
    /// Check if a skill execution is authorized.
    async fn is_authorized(
        &self,
        skill_name: &str,
        safety_level: SafetyLevel,
        token: Option<&str>,
    ) -> bool;
}

impl SkillManager {
    /// Create a new skill manager.
    pub fn new() -> Self {
        Self {
            skills: DashMap::new(),
            default_timeout: Duration::from_secs(300), // 5 minutes
            require_authorization: true,
            authorization_handler: None,
        }
    }

    /// Set the default execution timeout.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.default_timeout = timeout;
        self
    }

    /// Disable authorization requirement.
    pub fn without_authorization(mut self) -> Self {
        self.require_authorization = false;
        self
    }

    /// Set authorization handler.
    pub fn with_authorization_handler(mut self, handler: Arc<dyn AuthorizationHandler>) -> Self {
        self.authorization_handler = Some(handler);
        self
    }

    /// Register a skill.
    pub fn register<S: Skill>(&self, skill: S) -> SkillResult<()> {
        let name = skill.metadata().name.clone();

        if self.skills.contains_key(&name) {
            return Err(SkillError::AlreadyRegistered(name));
        }

        info!(skill = %name, "Registering skill");
        self.skills.insert(name, Arc::new(skill));
        Ok(())
    }

    /// Register a boxed skill.
    pub fn register_boxed(&self, skill: BoxedSkill) -> SkillResult<()> {
        let name = skill.metadata().name.clone();

        if self.skills.contains_key(&name) {
            return Err(SkillError::AlreadyRegistered(name));
        }

        info!(skill = %name, "Registering skill");
        self.skills.insert(name, skill);
        Ok(())
    }

    /// Unregister a skill.
    pub fn unregister(&self, name: &str) -> bool {
        if self.skills.remove(name).is_some() {
            info!(skill = %name, "Unregistered skill");
            true
        } else {
            false
        }
    }

    /// Get a skill by name.
    pub fn get(&self, name: &str) -> Option<BoxedSkill> {
        self.skills.get(name).map(|s| s.clone())
    }

    /// Check if a skill exists.
    pub fn contains(&self, name: &str) -> bool {
        self.skills.contains_key(name)
    }

    /// List all registered skill names.
    pub fn list(&self) -> Vec<String> {
        self.skills.iter().map(|e| e.key().clone()).collect()
    }

    /// Get all skill metadata.
    pub fn list_metadata(&self) -> Vec<SkillMetadata> {
        self.skills.iter().map(|e| e.value().metadata()).collect()
    }

    /// Get all skill schemas.
    pub fn list_schemas(&self) -> Vec<SkillSchema> {
        self.skills.iter().map(|e| e.value().schema()).collect()
    }

    /// Generate LLM tool definitions for all skills.
    pub fn to_tool_definitions(&self) -> Vec<serde_json::Value> {
        self.skills
            .iter()
            .map(|e| {
                let skill = e.value();
                let mut tool = skill.schema().to_tool_definition();
                if let Some(obj) = tool.as_object_mut() {
                    obj.insert(
                        "safety_level".to_string(),
                        serde_json::json!(skill.safety_level().to_string()),
                    );
                }
                tool
            })
            .collect()
    }

    /// Get the number of registered skills.
    pub fn len(&self) -> usize {
        self.skills.len()
    }

    /// Check if the manager is empty.
    pub fn is_empty(&self) -> bool {
        self.skills.is_empty()
    }

    /// Invoke a skill by name.
    pub async fn invoke(
        &self,
        name: &str,
        input: serde_json::Value,
        options: ExecutionOptions,
    ) -> SkillResult<SkillHandle> {
        let skill = self
            .get(name)
            .ok_or_else(|| SkillError::NotFound(name.to_string()))?;

        // Check authorization for critical skills
        if self.require_authorization && skill.safety_level().requires_authorization() {
            if let Some(handler) = &self.authorization_handler {
                let authorized = handler
                    .is_authorized(
                        name,
                        skill.safety_level(),
                        options.authorization_token.as_deref(),
                    )
                    .await;

                if !authorized {
                    return Err(SkillError::AuthorizationRequired {
                        level: skill.safety_level(),
                        reason: "Authorization token required for critical skill".to_string(),
                    });
                }
            } else if options.authorization_token.is_none() {
                return Err(SkillError::AuthorizationRequired {
                    level: skill.safety_level(),
                    reason: "No authorization token provided".to_string(),
                });
            }
        }

        // Validate input
        skill
            .validate_input(&input)
            .map_err(SkillError::InvalidInput)?;

        // Create handle
        let (handle, inner) = SkillHandle::new(name);

        // Check for dry run
        if options.dry_run {
            info!(skill = %name, id = %handle.id(), "Dry run - skipping execution");
            return Ok(handle);
        }

        // Spawn execution
        let timeout = options.timeout.unwrap_or(self.default_timeout);
        let skill_clone = skill.clone();
        let name_clone = name.to_string();

        tokio::spawn(async move {
            execute_skill(skill_clone, inner, input, timeout, name_clone).await;
        });

        Ok(handle)
    }

    /// Invoke a skill and wait for the result.
    pub async fn invoke_and_wait(
        &self,
        name: &str,
        input: serde_json::Value,
        options: ExecutionOptions,
    ) -> SkillResult {
        let handle = self.invoke(name, input, options).await?;
        handle.wait().await
    }
}

impl Default for SkillManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Execute a skill with timeout handling.
async fn execute_skill(
    skill: BoxedSkill,
    mut inner: SkillHandleInner,
    input: serde_json::Value,
    timeout: Duration,
    name: String,
) {
    inner.set_running();

    let ctx = SkillContext::new(ExecutionOptions::default());
    let ctx_clone = ctx.clone();

    // Check preconditions
    if let Err(e) = skill.check_preconditions(&input).await {
        warn!(skill = %name, error = %e, "Precondition check failed");
        inner.complete_failure(e);
        return;
    }

    // Execute with timeout
    let result = tokio::select! {
        result = skill.execute(ctx, input.clone()) => result,
        _ = tokio::time::sleep(timeout) => {
            ctx_clone.cancel();
            Err(SkillError::Timeout(timeout))
        }
        _ = async {
            loop {
                tokio::time::sleep(Duration::from_millis(100)).await;
                if inner.is_cancelled() {
                    ctx_clone.cancel();
                    break;
                }
            }
        } => {
            Err(SkillError::Cancelled)
        }
    };

    // Cleanup
    if let Err(e) = skill.cleanup().await {
        warn!(skill = %name, error = %e, "Cleanup failed");
    }

    match result {
        Ok(output) => {
            // Check postconditions
            if let Err(e) = skill.check_postconditions(&input, &output).await {
                warn!(skill = %name, error = %e, "Postcondition check failed");
                inner.complete_failure(e);
                return;
            }

            debug!(skill = %name, id = %inner.id, "Skill completed successfully");
            inner.complete_success(output);
        }
        Err(e) => {
            error!(skill = %name, id = %inner.id, error = %e, "Skill execution failed");
            inner.complete_failure(e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::ParameterSchema;

    struct EchoSkill;

    #[async_trait::async_trait]
    impl Skill for EchoSkill {
        fn metadata(&self) -> SkillMetadata {
            SkillMetadata::new("echo", "Echo the input")
        }

        fn schema(&self) -> SkillSchema {
            SkillSchema::new("echo", "Echo the input")
                .with_input(ParameterSchema::string("message", "Message to echo"))
        }

        async fn execute(&self, _ctx: SkillContext, input: serde_json::Value) -> SkillResult {
            Ok(serde_json::json!({
                "echoed": input["message"]
            }))
        }
    }

    struct SlowSkill {
        delay_ms: u64,
    }

    #[async_trait::async_trait]
    impl Skill for SlowSkill {
        fn metadata(&self) -> SkillMetadata {
            SkillMetadata::new("slow", "A slow skill")
        }

        fn schema(&self) -> SkillSchema {
            SkillSchema::new("slow", "A slow skill")
        }

        async fn execute(&self, ctx: SkillContext, _input: serde_json::Value) -> SkillResult {
            for i in 0..10 {
                if ctx.is_cancelled() {
                    return Err(SkillError::Cancelled);
                }
                ctx.publish_progress(i as f64 / 10.0, None);
                tokio::time::sleep(Duration::from_millis(self.delay_ms)).await;
            }
            Ok(serde_json::json!({"completed": true}))
        }
    }

    #[tokio::test]
    async fn test_register_and_invoke() {
        let manager = SkillManager::new().without_authorization();

        manager.register(EchoSkill).unwrap();

        let input = serde_json::json!({"message": "hello"});
        let result = manager
            .invoke_and_wait("echo", input, ExecutionOptions::default())
            .await
            .unwrap();

        assert_eq!(result["echoed"], "hello");
    }

    #[tokio::test]
    async fn test_skill_not_found() {
        let manager = SkillManager::new();

        let result = manager
            .invoke(
                "nonexistent",
                serde_json::json!({}),
                ExecutionOptions::default(),
            )
            .await;

        assert!(matches!(result, Err(SkillError::NotFound(_))));
    }

    #[tokio::test]
    async fn test_duplicate_registration() {
        let manager = SkillManager::new();

        manager.register(EchoSkill).unwrap();
        let result = manager.register(EchoSkill);

        assert!(matches!(result, Err(SkillError::AlreadyRegistered(_))));
    }

    #[tokio::test]
    async fn test_skill_cancellation() {
        let manager = SkillManager::new().without_authorization();

        manager.register(SlowSkill { delay_ms: 50 }).unwrap();

        let handle = manager
            .invoke("slow", serde_json::json!({}), ExecutionOptions::default())
            .await
            .unwrap();

        // Wait a bit then cancel
        tokio::time::sleep(Duration::from_millis(100)).await;
        handle.cancel();

        let result = handle.wait().await;
        assert!(matches!(result, Err(SkillError::Cancelled)));
    }

    #[tokio::test]
    async fn test_skill_timeout() {
        let manager = SkillManager::new()
            .without_authorization()
            .with_timeout(Duration::from_millis(100));

        manager.register(SlowSkill { delay_ms: 50 }).unwrap();

        let result = manager
            .invoke_and_wait("slow", serde_json::json!({}), ExecutionOptions::default())
            .await;

        assert!(matches!(result, Err(SkillError::Timeout(_))));
    }

    #[test]
    fn test_list_skills() {
        let manager = SkillManager::new();

        manager.register(EchoSkill).unwrap();

        assert_eq!(manager.len(), 1);
        assert!(manager.list().contains(&"echo".to_string()));
    }

    #[test]
    fn test_tool_definitions() {
        let manager = SkillManager::new();

        manager.register(EchoSkill).unwrap();

        let tools = manager.to_tool_definitions();
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0]["name"], "echo");
    }

    #[tokio::test]
    async fn test_dry_run() {
        let manager = SkillManager::new().without_authorization();

        manager.register(EchoSkill).unwrap();

        let options = ExecutionOptions::default().dry_run();
        let handle = manager
            .invoke("echo", serde_json::json!({"message": "test"}), options)
            .await
            .unwrap();

        // In dry run, handle is returned but skill is not executed
        assert!(handle.status().is_active());
    }
}
