//! Authorization management with dual authorization support.
//!
//! Provides role-based access control and dual authorization for critical operations.

use crate::audit::{AuditEvent, AuditLog};
use crate::context::SecurityContext;
use crate::error::{SecurityError, SecurityResult};
use async_trait::async_trait;
use dashmap::DashMap;
use parking_lot::RwLock;
use rus_skills::SafetyLevel;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::broadcast;
use tracing::{debug, info, warn};
use uuid::Uuid;

/// Result of an authorization check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthorizationResult {
    /// Access is allowed.
    Allowed,
    /// Access is denied.
    Denied { reason: String },
    /// Dual authorization is required.
    DualAuthRequired { request_id: Uuid },
    /// Dual authorization is pending.
    Pending { request_id: Uuid, approver: String },
}

impl AuthorizationResult {
    /// Check if authorized.
    pub fn is_allowed(&self) -> bool {
        matches!(self, AuthorizationResult::Allowed)
    }

    /// Check if denied.
    pub fn is_denied(&self) -> bool {
        matches!(self, AuthorizationResult::Denied { .. })
    }

    /// Check if dual auth is required.
    pub fn requires_dual_auth(&self) -> bool {
        matches!(
            self,
            AuthorizationResult::DualAuthRequired { .. }
                | AuthorizationResult::Pending { .. }
        )
    }
}

/// Authorization policy defining access rules.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AuthorizationPolicy {
    /// Role definitions.
    pub roles: HashMap<String, RoleDefinition>,

    /// Default role for unassigned users.
    pub default_role: Option<String>,

    /// Skills requiring dual authorization.
    pub dual_auth_skills: HashSet<String>,

    /// Safety levels requiring dual authorization.
    pub dual_auth_safety_levels: HashSet<SafetyLevel>,

    /// Timeout for dual authorization requests.
    #[serde(with = "duration_serde")]
    pub dual_auth_timeout: Duration,
}

impl AuthorizationPolicy {
    /// Create a new authorization policy.
    pub fn new() -> Self {
        Self {
            roles: HashMap::new(),
            default_role: None,
            dual_auth_skills: HashSet::new(),
            dual_auth_safety_levels: HashSet::new(),
            dual_auth_timeout: Duration::from_secs(300), // 5 minutes
        }
    }

    /// Add a role definition.
    pub fn with_role(mut self, name: impl Into<String>, role: RoleDefinition) -> Self {
        self.roles.insert(name.into(), role);
        self
    }

    /// Set the default role.
    pub fn with_default_role(mut self, role: impl Into<String>) -> Self {
        self.default_role = Some(role.into());
        self
    }

    /// Require dual auth for a skill.
    pub fn require_dual_auth_for_skill(mut self, skill: impl Into<String>) -> Self {
        self.dual_auth_skills.insert(skill.into());
        self
    }

    /// Require dual auth for a safety level.
    pub fn require_dual_auth_for_safety(mut self, level: SafetyLevel) -> Self {
        self.dual_auth_safety_levels.insert(level);
        self
    }

    /// Set dual auth timeout.
    pub fn with_dual_auth_timeout(mut self, timeout: Duration) -> Self {
        self.dual_auth_timeout = timeout;
        self
    }

    /// Check if dual auth is required.
    pub fn requires_dual_auth(&self, skill: &str, safety_level: SafetyLevel) -> bool {
        self.dual_auth_skills.contains(skill)
            || self.dual_auth_safety_levels.contains(&safety_level)
    }
}

/// Definition of a role with permissions.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RoleDefinition {
    /// Role name.
    pub name: String,

    /// Description.
    pub description: Option<String>,

    /// Allowed skill patterns.
    pub allowed_skills: Vec<String>,

    /// Denied skill patterns.
    pub denied_skills: Vec<String>,

    /// Maximum safety level allowed.
    pub max_safety_level: SafetyLevel,

    /// Whether this role can approve dual auth requests.
    pub can_approve: bool,

    /// Roles this role inherits from.
    pub inherits: Vec<String>,
}

impl RoleDefinition {
    /// Create a new role.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Default::default()
        }
    }

    /// Set description.
    pub fn with_description(mut self, desc: impl Into<String>) -> Self {
        self.description = Some(desc.into());
        self
    }

    /// Allow a skill pattern.
    pub fn allow_skill(mut self, pattern: impl Into<String>) -> Self {
        self.allowed_skills.push(pattern.into());
        self
    }

    /// Deny a skill pattern.
    pub fn deny_skill(mut self, pattern: impl Into<String>) -> Self {
        self.denied_skills.push(pattern.into());
        self
    }

    /// Set maximum safety level.
    pub fn with_max_safety(mut self, level: SafetyLevel) -> Self {
        self.max_safety_level = level;
        self
    }

    /// Allow approving dual auth.
    pub fn with_approve_permission(mut self) -> Self {
        self.can_approve = true;
        self
    }

    /// Inherit from another role.
    pub fn inherits_from(mut self, role: impl Into<String>) -> Self {
        self.inherits.push(role.into());
        self
    }

    /// Check if a skill is allowed.
    pub fn is_skill_allowed(&self, skill: &str) -> bool {
        // Check denied first
        for pattern in &self.denied_skills {
            if matches_pattern(pattern, skill) {
                return false;
            }
        }

        // Check allowed
        for pattern in &self.allowed_skills {
            if matches_pattern(pattern, skill) {
                return true;
            }
        }

        // Default deny if no patterns matched
        false
    }
}

/// A pending dual authorization request.
#[derive(Debug, Clone)]
pub struct DualAuthRequest {
    /// Request ID.
    pub id: Uuid,

    /// Operation being authorized.
    pub operation: String,

    /// Skill name.
    pub skill: String,

    /// Safety level.
    pub safety_level: SafetyLevel,

    /// User requesting authorization.
    pub requester: String,

    /// When the request was created.
    pub created_at: Instant,

    /// When the request expires.
    pub expires_at: Instant,

    /// Approval status.
    pub status: DualAuthStatus,

    /// Who approved/denied.
    pub decided_by: Option<String>,

    /// Context data.
    pub context: serde_json::Value,
}

/// Status of a dual authorization request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DualAuthStatus {
    /// Waiting for approval.
    Pending,
    /// Approved.
    Approved,
    /// Denied.
    Denied,
    /// Expired.
    Expired,
}

/// Authorization manager.
pub struct AuthorizationManager {
    /// Authorization policy.
    policy: Arc<RwLock<AuthorizationPolicy>>,

    /// User role assignments.
    user_roles: DashMap<String, String>,

    /// Pending dual auth requests.
    pending_requests: DashMap<Uuid, DualAuthRequest>,

    /// Broadcast channel for dual auth decisions.
    decision_tx: broadcast::Sender<(Uuid, DualAuthStatus)>,

    /// Audit log.
    audit_log: Option<Arc<AuditLog>>,
}

impl AuthorizationManager {
    /// Create a new authorization manager.
    pub fn new() -> Self {
        let (tx, _) = broadcast::channel(100);
        Self {
            policy: Arc::new(RwLock::new(AuthorizationPolicy::new())),
            user_roles: DashMap::new(),
            pending_requests: DashMap::new(),
            decision_tx: tx,
            audit_log: None,
        }
    }

    /// Create with a policy.
    pub fn with_policy(policy: AuthorizationPolicy) -> Self {
        let manager = Self::new();
        *manager.policy.write() = policy;
        manager
    }

    /// Set the audit log.
    pub fn with_audit_log(mut self, log: Arc<AuditLog>) -> Self {
        self.audit_log = Some(log);
        self
    }

    /// Update the policy.
    pub fn set_policy(&self, policy: AuthorizationPolicy) {
        *self.policy.write() = policy;
    }

    /// Get the current policy.
    pub fn policy(&self) -> AuthorizationPolicy {
        self.policy.read().clone()
    }

    /// Assign a role to a user.
    pub fn assign_role(&self, user: impl Into<String>, role: impl Into<String>) {
        let user = user.into();
        let role = role.into();
        debug!(user = %user, role = %role, "Assigning role");
        self.user_roles.insert(user, role);
    }

    /// Get a user's role.
    pub fn get_role(&self, user: &str) -> Option<String> {
        self.user_roles.get(user).map(|r| r.clone())
    }

    /// Get the role definition for a user.
    fn get_role_definition(&self, user: &str) -> Option<RoleDefinition> {
        let role_name = self.get_role(user)
            .or_else(|| self.policy.read().default_role.clone())?;

        self.policy.read().roles.get(&role_name).cloned()
    }

    /// Check authorization for a skill.
    pub async fn check(
        &self,
        ctx: &SecurityContext,
        skill: &str,
        safety_level: SafetyLevel,
    ) -> AuthorizationResult {
        let identity = &ctx.identity.name;

        // Get role definition
        let role = match self.get_role_definition(identity) {
            Some(r) => r,
            None => {
                self.audit(AuditEvent::AuthorizationCheck {
                    identity: identity.clone(),
                    resource: skill.to_string(),
                    allowed: false,
                });
                return AuthorizationResult::Denied {
                    reason: format!("No role assigned to '{}'", identity),
                };
            }
        };

        // Check safety level
        if safety_level > role.max_safety_level {
            self.audit(AuditEvent::AuthorizationCheck {
                identity: identity.clone(),
                resource: skill.to_string(),
                allowed: false,
            });
            return AuthorizationResult::Denied {
                reason: format!(
                    "Safety level {:?} exceeds maximum {:?} for role '{}'",
                    safety_level, role.max_safety_level, role.name
                ),
            };
        }

        // Check skill permissions
        if !role.is_skill_allowed(skill) {
            self.audit(AuditEvent::AuthorizationCheck {
                identity: identity.clone(),
                resource: skill.to_string(),
                allowed: false,
            });
            return AuthorizationResult::Denied {
                reason: format!("Skill '{}' not allowed for role '{}'", skill, role.name),
            };
        }

        // Check if dual authorization is required
        let policy = self.policy.read();
        if policy.requires_dual_auth(skill, safety_level) {
            // Check for existing pending request
            for request in self.pending_requests.iter() {
                if request.requester == *identity
                    && request.skill == skill
                    && request.status == DualAuthStatus::Pending
                {
                    if request.expires_at > Instant::now() {
                        return AuthorizationResult::Pending {
                            request_id: request.id,
                            approver: request.decided_by.clone().unwrap_or_default(),
                        };
                    }
                }
            }

            // Create new request
            let request_id = self.create_dual_auth_request(identity, skill, safety_level);
            return AuthorizationResult::DualAuthRequired { request_id };
        }

        self.audit(AuditEvent::AuthorizationCheck {
            identity: identity.clone(),
            resource: skill.to_string(),
            allowed: true,
        });

        AuthorizationResult::Allowed
    }

    /// Check if authorized (simplified, non-dual-auth).
    pub async fn is_authorized(
        &self,
        ctx: &SecurityContext,
        skill: &str,
        safety_level: SafetyLevel,
    ) -> bool {
        self.check(ctx, skill, safety_level).await.is_allowed()
    }

    /// Create a dual authorization request.
    fn create_dual_auth_request(
        &self,
        requester: &str,
        skill: &str,
        safety_level: SafetyLevel,
    ) -> Uuid {
        let policy = self.policy.read();
        let now = Instant::now();

        let request = DualAuthRequest {
            id: Uuid::new_v4(),
            operation: format!("Execute skill '{}'", skill),
            skill: skill.to_string(),
            safety_level,
            requester: requester.to_string(),
            created_at: now,
            expires_at: now + policy.dual_auth_timeout,
            status: DualAuthStatus::Pending,
            decided_by: None,
            context: serde_json::Value::Null,
        };

        let id = request.id;
        info!(
            request_id = %id,
            skill = %skill,
            requester = %requester,
            "Created dual authorization request"
        );

        self.audit(AuditEvent::DualAuthRequest {
            operation: request.operation.clone(),
            requester: requester.to_string(),
        });

        self.pending_requests.insert(id, request);
        id
    }

    /// Approve a dual authorization request.
    pub fn approve(
        &self,
        request_id: Uuid,
        approver: &str,
    ) -> SecurityResult<()> {
        self.decide(request_id, approver, true)
    }

    /// Deny a dual authorization request.
    pub fn deny(
        &self,
        request_id: Uuid,
        approver: &str,
    ) -> SecurityResult<()> {
        self.decide(request_id, approver, false)
    }

    /// Make a decision on a dual auth request.
    fn decide(
        &self,
        request_id: Uuid,
        approver: &str,
        approved: bool,
    ) -> SecurityResult<()> {
        // Check approver has permission
        if let Some(role) = self.get_role_definition(approver) {
            if !role.can_approve {
                return Err(SecurityError::AuthorizationDenied(
                    format!("User '{}' does not have approval permission", approver),
                ));
            }
        } else {
            return Err(SecurityError::AuthorizationDenied(
                format!("Unknown approver: {}", approver),
            ));
        }

        // Get and update request
        let mut request = self
            .pending_requests
            .get_mut(&request_id)
            .ok_or_else(|| SecurityError::Internal(format!(
                "Dual auth request not found: {}",
                request_id
            )))?;

        // Check not expired
        if Instant::now() > request.expires_at {
            request.status = DualAuthStatus::Expired;
            return Err(SecurityError::DualAuthorizationExpired);
        }

        // Check requester is not approver
        if request.requester == approver {
            return Err(SecurityError::AuthorizationDenied(
                "Cannot approve own request".to_string(),
            ));
        }

        // Update status
        let status = if approved {
            DualAuthStatus::Approved
        } else {
            DualAuthStatus::Denied
        };

        request.status = status;
        request.decided_by = Some(approver.to_string());

        info!(
            request_id = %request_id,
            approved = approved,
            approver = %approver,
            "Dual authorization decision"
        );

        self.audit(AuditEvent::DualAuthDecision {
            operation: request.operation.clone(),
            approver: approver.to_string(),
            approved,
        });

        // Broadcast decision
        let _ = self.decision_tx.send((request_id, status));

        Ok(())
    }

    /// Wait for a dual authorization decision.
    pub async fn wait_for_decision(
        &self,
        request_id: Uuid,
        timeout: Duration,
    ) -> SecurityResult<bool> {
        let mut rx = self.decision_tx.subscribe();

        let deadline = Instant::now() + timeout;

        loop {
            // Check if already decided
            if let Some(request) = self.pending_requests.get(&request_id) {
                match request.status {
                    DualAuthStatus::Approved => return Ok(true),
                    DualAuthStatus::Denied => return Ok(false),
                    DualAuthStatus::Expired => {
                        return Err(SecurityError::DualAuthorizationExpired)
                    }
                    DualAuthStatus::Pending => {}
                }
            } else {
                return Err(SecurityError::Internal(format!(
                    "Request not found: {}",
                    request_id
                )));
            }

            // Check timeout
            if Instant::now() >= deadline {
                return Err(SecurityError::DualAuthorizationExpired);
            }

            // Wait for broadcast
            let remaining = deadline - Instant::now();
            match tokio::time::timeout(remaining, rx.recv()).await {
                Ok(Ok((id, status))) if id == request_id => {
                    return match status {
                        DualAuthStatus::Approved => Ok(true),
                        DualAuthStatus::Denied => Ok(false),
                        _ => Err(SecurityError::DualAuthorizationExpired),
                    };
                }
                Ok(Ok(_)) => continue, // Different request
                Ok(Err(_)) => continue,
                Err(_) => return Err(SecurityError::DualAuthorizationExpired),
            }
        }
    }

    /// Get pending requests for an approver.
    pub fn pending_for_approver(&self, approver: &str) -> Vec<DualAuthRequest> {
        // Check approver has permission
        if let Some(role) = self.get_role_definition(approver) {
            if !role.can_approve {
                return Vec::new();
            }
        } else {
            return Vec::new();
        }

        let now = Instant::now();
        self.pending_requests
            .iter()
            .filter(|r| r.status == DualAuthStatus::Pending && r.expires_at > now)
            .map(|r| r.clone())
            .collect()
    }

    /// Clean up expired requests.
    pub fn cleanup_expired(&self) -> usize {
        let now = Instant::now();
        let mut removed = 0;

        self.pending_requests.retain(|_, request| {
            if request.expires_at <= now && request.status == DualAuthStatus::Pending {
                removed += 1;
                false
            } else {
                true
            }
        });

        if removed > 0 {
            debug!(count = removed, "Cleaned up expired dual auth requests");
        }

        removed
    }

    /// Audit an event.
    fn audit(&self, event: AuditEvent) {
        if let Some(ref log) = self.audit_log {
            let _ = log.log(event);
        }
    }
}

impl Default for AuthorizationManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Check if a name matches a pattern.
fn matches_pattern(pattern: &str, name: &str) -> bool {
    if pattern == "*" {
        return true;
    }

    if pattern.ends_with('*') {
        let prefix = &pattern[..pattern.len() - 1];
        return name.starts_with(prefix);
    }

    if pattern.starts_with('*') {
        let suffix = &pattern[1..];
        return name.ends_with(suffix);
    }

    pattern == name
}

/// Serde helper for Duration.
mod duration_serde {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::time::Duration;

    pub fn serialize<S>(duration: &Duration, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        duration.as_secs().serialize(serializer)
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Duration, D::Error>
    where
        D: Deserializer<'de>,
    {
        let secs = u64::deserialize(deserializer)?;
        Ok(Duration::from_secs(secs))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Identity;

    fn test_context(name: &str) -> SecurityContext {
        SecurityContext::new(Identity::new(name))
    }

    #[test]
    fn test_role_definition() {
        let role = RoleDefinition::new("operator")
            .allow_skill("navigate_*")
            .deny_skill("navigate_dangerous")
            .with_max_safety(SafetyLevel::HighRisk);

        assert!(role.is_skill_allowed("navigate_to"));
        assert!(role.is_skill_allowed("navigate_home"));
        assert!(!role.is_skill_allowed("navigate_dangerous"));
        assert!(!role.is_skill_allowed("reboot"));
    }

    #[test]
    fn test_pattern_matching() {
        assert!(matches_pattern("*", "anything"));
        assert!(matches_pattern("navigate_*", "navigate_to"));
        assert!(matches_pattern("*_status", "battery_status"));
        assert!(!matches_pattern("navigate_*", "move_to"));
    }

    #[tokio::test]
    async fn test_authorization_allowed() {
        let policy = AuthorizationPolicy::new()
            .with_role(
                "operator",
                RoleDefinition::new("operator")
                    .allow_skill("*")
                    .with_max_safety(SafetyLevel::LowRisk),
            )
            .with_default_role("operator");

        let manager = AuthorizationManager::with_policy(policy);
        let ctx = test_context("user1");

        let result = manager.check(&ctx, "navigate_to", SafetyLevel::ReadOnly).await;
        assert!(result.is_allowed());
    }

    #[tokio::test]
    async fn test_authorization_denied_safety() {
        let policy = AuthorizationPolicy::new()
            .with_role(
                "operator",
                RoleDefinition::new("operator")
                    .allow_skill("*")
                    .with_max_safety(SafetyLevel::LowRisk),
            )
            .with_default_role("operator");

        let manager = AuthorizationManager::with_policy(policy);
        let ctx = test_context("user1");

        let result = manager.check(&ctx, "emergency_stop", SafetyLevel::Critical).await;
        assert!(result.is_denied());
    }

    #[tokio::test]
    async fn test_authorization_denied_skill() {
        let policy = AuthorizationPolicy::new()
            .with_role(
                "viewer",
                RoleDefinition::new("viewer")
                    .allow_skill("view_*")
                    .with_max_safety(SafetyLevel::ReadOnly),
            )
            .with_default_role("viewer");

        let manager = AuthorizationManager::with_policy(policy);
        let ctx = test_context("user1");

        let result = manager.check(&ctx, "execute_command", SafetyLevel::ReadOnly).await;
        assert!(result.is_denied());
    }

    #[tokio::test]
    async fn test_dual_auth_required() {
        let policy = AuthorizationPolicy::new()
            .with_role(
                "operator",
                RoleDefinition::new("operator")
                    .allow_skill("*")
                    .with_max_safety(SafetyLevel::Critical),
            )
            .with_default_role("operator")
            .require_dual_auth_for_safety(SafetyLevel::Critical);

        let manager = AuthorizationManager::with_policy(policy);
        let ctx = test_context("user1");

        let result = manager.check(&ctx, "emergency_stop", SafetyLevel::Critical).await;
        assert!(result.requires_dual_auth());
    }

    #[tokio::test]
    async fn test_dual_auth_approval() {
        let policy = AuthorizationPolicy::new()
            .with_role(
                "operator",
                RoleDefinition::new("operator")
                    .allow_skill("*")
                    .with_max_safety(SafetyLevel::Critical),
            )
            .with_role(
                "supervisor",
                RoleDefinition::new("supervisor")
                    .allow_skill("*")
                    .with_max_safety(SafetyLevel::Critical)
                    .with_approve_permission(),
            )
            .with_default_role("operator")
            .require_dual_auth_for_skill("critical_action");

        let manager = AuthorizationManager::with_policy(policy);
        manager.assign_role("supervisor1", "supervisor");

        let ctx = test_context("user1");

        let result = manager.check(&ctx, "critical_action", SafetyLevel::LowRisk).await;

        if let AuthorizationResult::DualAuthRequired { request_id } = result {
            // Approve the request
            manager.approve(request_id, "supervisor1").unwrap();

            // Check status
            let request = manager.pending_requests.get(&request_id).unwrap();
            assert_eq!(request.status, DualAuthStatus::Approved);
        } else {
            panic!("Expected DualAuthRequired");
        }
    }

    #[tokio::test]
    async fn test_cannot_self_approve() {
        let policy = AuthorizationPolicy::new()
            .with_role(
                "admin",
                RoleDefinition::new("admin")
                    .allow_skill("*")
                    .with_max_safety(SafetyLevel::Critical)
                    .with_approve_permission(),
            )
            .with_default_role("admin")
            .require_dual_auth_for_skill("critical_action");

        let manager = AuthorizationManager::with_policy(policy);
        let ctx = test_context("admin1");

        let result = manager.check(&ctx, "critical_action", SafetyLevel::LowRisk).await;

        if let AuthorizationResult::DualAuthRequired { request_id } = result {
            let err = manager.approve(request_id, "admin1");
            assert!(matches!(err, Err(SecurityError::AuthorizationDenied(_))));
        } else {
            panic!("Expected DualAuthRequired");
        }
    }

    #[test]
    fn test_role_assignment() {
        let manager = AuthorizationManager::new();
        manager.assign_role("user1", "operator");

        assert_eq!(manager.get_role("user1"), Some("operator".to_string()));
        assert_eq!(manager.get_role("user2"), None);
    }
}
