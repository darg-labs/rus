//! Security integration for reasoning operations.
//!
//! Provides security checks and audit logging for LLM-driven actions.

use crate::error::ReasoningResult;
use crate::router::RouterResponse;
use crate::tools::ToolCall;
use rus_security::{
    audit::{AuditEvent, AuditLog},
    authorization::AuthorizationManager,
    context::SecurityContext,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tracing::{debug, warn};

/// Security configuration for reasoning operations.
#[derive(Debug, Clone)]
pub struct SecurityConfig {
    /// Whether to require authorization for tool calls.
    pub require_authorization: bool,

    /// Whether to audit all operations.
    pub audit_all_operations: bool,

    /// Tools that require explicit confirmation.
    pub confirmation_required_tools: Vec<String>,

    /// Tools that are blocked from LLM access.
    pub blocked_tools: Vec<String>,
}

impl Default for SecurityConfig {
    fn default() -> Self {
        Self {
            require_authorization: true,
            audit_all_operations: true,
            confirmation_required_tools: vec![
                "emergency_stop".to_string(),
                "shutdown".to_string(),
                "delete".to_string(),
            ],
            blocked_tools: Vec::new(),
        }
    }
}

impl SecurityConfig {
    /// Disable authorization requirement.
    pub fn without_authorization(mut self) -> Self {
        self.require_authorization = false;
        self
    }

    /// Disable auditing.
    pub fn without_auditing(mut self) -> Self {
        self.audit_all_operations = false;
        self
    }

    /// Add a tool that requires confirmation.
    pub fn with_confirmation_required(mut self, tool: impl Into<String>) -> Self {
        self.confirmation_required_tools.push(tool.into());
        self
    }

    /// Block a tool from LLM access.
    pub fn with_blocked_tool(mut self, tool: impl Into<String>) -> Self {
        self.blocked_tools.push(tool.into());
        self
    }
}

/// Security guard for reasoning operations.
pub struct ReasoningSecurityGuard {
    /// Configuration.
    config: SecurityConfig,

    /// Authorization manager.
    authorization: Option<Arc<AuthorizationManager>>,

    /// Audit log.
    audit_log: Option<Arc<AuditLog>>,
}

impl ReasoningSecurityGuard {
    /// Create a new security guard.
    pub fn new(config: SecurityConfig) -> Self {
        Self {
            config,
            authorization: None,
            audit_log: None,
        }
    }

    /// Set the authorization manager.
    pub fn with_authorization(mut self, manager: Arc<AuthorizationManager>) -> Self {
        self.authorization = Some(manager);
        self
    }

    /// Set the audit log.
    pub fn with_audit_log(mut self, log: Arc<AuditLog>) -> Self {
        self.audit_log = Some(log);
        self
    }

    /// Check if a tool call is allowed.
    pub async fn check_tool_call(
        &self,
        call: &ToolCall,
        context: &SecurityContext,
    ) -> ReasoningResult<ToolCallDecision> {
        // Check if tool is blocked
        if self.config.blocked_tools.contains(&call.name) {
            warn!(tool = %call.name, "Tool is blocked from LLM access");
            self.audit_tool_blocked(call, context);
            return Ok(ToolCallDecision::Blocked {
                reason: format!("Tool '{}' is blocked from LLM-initiated access", call.name),
            });
        }

        // Check if confirmation is required
        if self.config.confirmation_required_tools.contains(&call.name) {
            debug!(tool = %call.name, "Tool requires confirmation");
            return Ok(ToolCallDecision::RequiresConfirmation {
                reason: format!(
                    "Tool '{}' requires explicit confirmation before execution",
                    call.name
                ),
            });
        }

        // Check authorization if enabled
        if self.config.require_authorization {
            if let Some(ref manager) = self.authorization {
                let is_allowed = manager
                    .is_authorized(context, &call.name, rus_skills::SafetyLevel::LowRisk)
                    .await;

                if !is_allowed {
                    warn!(
                        tool = %call.name,
                        identity = %context.identity.name,
                        "Tool call not authorized"
                    );
                    self.audit_tool_denied(call, context);
                    return Ok(ToolCallDecision::Denied {
                        reason: format!("Authorization denied for tool '{}'", call.name),
                    });
                }
            }
        }

        // Log allowed operation
        self.audit_tool_allowed(call, context);

        Ok(ToolCallDecision::Allowed)
    }

    /// Audit a user input.
    pub fn audit_user_input(&self, input: &str, context: &SecurityContext) {
        if !self.config.audit_all_operations {
            return;
        }

        if let Some(ref log) = self.audit_log {
            let event = AuditEvent::Custom {
                category: "reasoning".to_string(),
                details: format!(
                    "User input received (length: {}) from '{}'",
                    input.len(),
                    context.identity.name
                ),
            };

            if let Err(e) = log.log(event) {
                warn!(error = %e, "Failed to audit user input");
            }
        }
    }

    /// Audit a reasoning response.
    pub fn audit_response(&self, response: &RouterResponse, context: &SecurityContext) {
        if !self.config.audit_all_operations {
            return;
        }

        if let Some(ref log) = self.audit_log {
            let event = AuditEvent::Custom {
                category: "reasoning".to_string(),
                details: format!(
                    "Response generated for '{}': {} tool calls, {} iterations",
                    context.identity.name,
                    response.tool_calls.len(),
                    response.iterations
                ),
            };

            if let Err(e) = log.log(event) {
                warn!(error = %e, "Failed to audit response");
            }
        }
    }

    /// Audit a blocked tool call.
    fn audit_tool_blocked(&self, call: &ToolCall, context: &SecurityContext) {
        if let Some(ref log) = self.audit_log {
            let event = AuditEvent::AuthorizationCheck {
                identity: context.identity.name.clone(),
                resource: format!("tool:{}", call.name),
                allowed: false,
            };

            if let Err(e) = log.log(event) {
                warn!(error = %e, "Failed to audit blocked tool");
            }
        }
    }

    /// Audit a denied tool call.
    fn audit_tool_denied(&self, call: &ToolCall, context: &SecurityContext) {
        if let Some(ref log) = self.audit_log {
            let event = AuditEvent::AuthorizationCheck {
                identity: context.identity.name.clone(),
                resource: format!("tool:{}", call.name),
                allowed: false,
            };

            if let Err(e) = log.log(event) {
                warn!(error = %e, "Failed to audit denied tool");
            }
        }
    }

    /// Audit an allowed tool call.
    fn audit_tool_allowed(&self, call: &ToolCall, context: &SecurityContext) {
        if !self.config.audit_all_operations {
            return;
        }

        if let Some(ref log) = self.audit_log {
            let event = AuditEvent::SkillExecution {
                skill: call.name.clone(),
                identity: context.identity.name.clone(),
                success: true,
            };

            if let Err(e) = log.log(event) {
                warn!(error = %e, "Failed to audit allowed tool");
            }
        }
    }
}

/// Decision for a tool call security check.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ToolCallDecision {
    /// Tool call is allowed.
    Allowed,

    /// Tool call requires confirmation.
    RequiresConfirmation {
        /// Reason for requiring confirmation.
        reason: String,
    },

    /// Tool call is denied.
    Denied {
        /// Reason for denial.
        reason: String,
    },

    /// Tool call is blocked.
    Blocked {
        /// Reason for blocking.
        reason: String,
    },
}

impl ToolCallDecision {
    /// Check if the decision allows execution.
    pub fn is_allowed(&self) -> bool {
        matches!(self, ToolCallDecision::Allowed)
    }

    /// Check if confirmation is required.
    pub fn requires_confirmation(&self) -> bool {
        matches!(self, ToolCallDecision::RequiresConfirmation { .. })
    }

    /// Check if the call is blocked or denied.
    pub fn is_blocked(&self) -> bool {
        matches!(
            self,
            ToolCallDecision::Denied { .. } | ToolCallDecision::Blocked { .. }
        )
    }
}

/// Builder for security-aware reasoning.
pub struct SecureReasoningBuilder {
    config: SecurityConfig,
    authorization: Option<Arc<AuthorizationManager>>,
    audit_log: Option<Arc<AuditLog>>,
}

impl SecureReasoningBuilder {
    /// Create a new builder.
    pub fn new() -> Self {
        Self {
            config: SecurityConfig::default(),
            authorization: None,
            audit_log: None,
        }
    }

    /// Set the security configuration.
    pub fn config(mut self, config: SecurityConfig) -> Self {
        self.config = config;
        self
    }

    /// Set the authorization manager.
    pub fn authorization(mut self, manager: Arc<AuthorizationManager>) -> Self {
        self.authorization = Some(manager);
        self
    }

    /// Set the audit log.
    pub fn audit_log(mut self, log: Arc<AuditLog>) -> Self {
        self.audit_log = Some(log);
        self
    }

    /// Build the security guard.
    pub fn build(self) -> ReasoningSecurityGuard {
        let mut guard = ReasoningSecurityGuard::new(self.config);

        if let Some(auth) = self.authorization {
            guard = guard.with_authorization(auth);
        }

        if let Some(log) = self.audit_log {
            guard = guard.with_audit_log(log);
        }

        guard
    }
}

impl Default for SecureReasoningBuilder {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rus_security::context::Identity;

    fn create_test_context() -> SecurityContext {
        SecurityContext::new(Identity::new("test_user"))
    }

    #[test]
    fn test_security_config_defaults() {
        let config = SecurityConfig::default();
        assert!(config.require_authorization);
        assert!(config.audit_all_operations);
        assert!(config
            .confirmation_required_tools
            .contains(&"emergency_stop".to_string()));
    }

    #[test]
    fn test_security_config_builder() {
        let config = SecurityConfig::default()
            .without_authorization()
            .with_blocked_tool("dangerous_tool")
            .with_confirmation_required("sensitive_tool");

        assert!(!config.require_authorization);
        assert!(config.blocked_tools.contains(&"dangerous_tool".to_string()));
        assert!(config
            .confirmation_required_tools
            .contains(&"sensitive_tool".to_string()));
    }

    #[tokio::test]
    async fn test_blocked_tool() {
        let config = SecurityConfig::default().with_blocked_tool("forbidden");
        let guard = ReasoningSecurityGuard::new(config);
        let context = create_test_context();

        let call = ToolCall::new("call_1", "forbidden", serde_json::json!({}));
        let decision = guard.check_tool_call(&call, &context).await.unwrap();

        assert!(matches!(decision, ToolCallDecision::Blocked { .. }));
    }

    #[tokio::test]
    async fn test_confirmation_required_tool() {
        let config = SecurityConfig::default();
        let guard = ReasoningSecurityGuard::new(config);
        let context = create_test_context();

        let call = ToolCall::new("call_1", "emergency_stop", serde_json::json!({}));
        let decision = guard.check_tool_call(&call, &context).await.unwrap();

        assert!(matches!(
            decision,
            ToolCallDecision::RequiresConfirmation { .. }
        ));
    }

    #[tokio::test]
    async fn test_allowed_tool_no_auth() {
        let config = SecurityConfig::default().without_authorization();
        let guard = ReasoningSecurityGuard::new(config);
        let context = create_test_context();

        let call = ToolCall::new("call_1", "navigate", serde_json::json!({}));
        let decision = guard.check_tool_call(&call, &context).await.unwrap();

        assert!(matches!(decision, ToolCallDecision::Allowed));
    }

    #[test]
    fn test_tool_call_decision_methods() {
        assert!(ToolCallDecision::Allowed.is_allowed());
        assert!(!ToolCallDecision::Allowed.requires_confirmation());
        assert!(!ToolCallDecision::Allowed.is_blocked());

        let confirmation = ToolCallDecision::RequiresConfirmation {
            reason: "test".to_string(),
        };
        assert!(!confirmation.is_allowed());
        assert!(confirmation.requires_confirmation());
        assert!(!confirmation.is_blocked());

        let denied = ToolCallDecision::Denied {
            reason: "test".to_string(),
        };
        assert!(!denied.is_allowed());
        assert!(denied.is_blocked());
    }

    #[test]
    fn test_secure_reasoning_builder() {
        let guard = SecureReasoningBuilder::new()
            .config(SecurityConfig::default().without_authorization())
            .build();

        // Verify config was applied
        assert!(!guard.config.require_authorization);
    }
}
