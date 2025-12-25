//! Security context for request-scoped security information.
//!
//! The security context carries identity and authorization information
//! through the request processing pipeline.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;
use uuid::Uuid;

/// Identity information for a principal.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Identity {
    /// Unique identifier.
    pub id: String,

    /// Human-readable name.
    pub name: String,

    /// Identity type.
    pub identity_type: IdentityType,

    /// Additional attributes.
    #[serde(default)]
    pub attributes: HashMap<String, String>,
}

impl Identity {
    /// Create a new identity.
    pub fn new(name: impl Into<String>) -> Self {
        let name = name.into();
        Self {
            id: Uuid::new_v4().to_string(),
            name,
            identity_type: IdentityType::User,
            attributes: HashMap::new(),
        }
    }

    /// Create a system identity.
    pub fn system() -> Self {
        Self {
            id: "system".to_string(),
            name: "System".to_string(),
            identity_type: IdentityType::System,
            attributes: HashMap::new(),
        }
    }

    /// Create a node identity.
    pub fn node(name: impl Into<String>) -> Self {
        let name = name.into();
        Self {
            id: Uuid::new_v4().to_string(),
            name,
            identity_type: IdentityType::Node,
            attributes: HashMap::new(),
        }
    }

    /// Create a service identity.
    pub fn service(name: impl Into<String>) -> Self {
        let name = name.into();
        Self {
            id: Uuid::new_v4().to_string(),
            name,
            identity_type: IdentityType::Service,
            attributes: HashMap::new(),
        }
    }

    /// Set an attribute.
    pub fn with_attribute(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.attributes.insert(key.into(), value.into());
        self
    }

    /// Get an attribute.
    pub fn get_attribute(&self, key: &str) -> Option<&str> {
        self.attributes.get(key).map(|s| s.as_str())
    }

    /// Check if this is a system identity.
    pub fn is_system(&self) -> bool {
        matches!(self.identity_type, IdentityType::System)
    }

    /// Check if this is a user identity.
    pub fn is_user(&self) -> bool {
        matches!(self.identity_type, IdentityType::User)
    }

    /// Check if this is a node identity.
    pub fn is_node(&self) -> bool {
        matches!(self.identity_type, IdentityType::Node)
    }
}

/// Type of identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum IdentityType {
    /// Human user.
    #[default]
    User,
    /// ROS node.
    Node,
    /// System service.
    Service,
    /// External system.
    External,
    /// System itself.
    System,
}

impl std::fmt::Display for IdentityType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            IdentityType::User => write!(f, "user"),
            IdentityType::Node => write!(f, "node"),
            IdentityType::Service => write!(f, "service"),
            IdentityType::External => write!(f, "external"),
            IdentityType::System => write!(f, "system"),
        }
    }
}

/// Security context for a request or operation.
#[derive(Debug, Clone)]
pub struct SecurityContext {
    /// The identity making the request.
    pub identity: Identity,

    /// Session ID if part of a session.
    pub session_id: Option<String>,

    /// When the context was created.
    pub created_at: Instant,

    /// Authentication method used.
    pub auth_method: Option<String>,

    /// Whether the identity has been authenticated.
    pub authenticated: bool,

    /// Correlation ID for tracing.
    pub correlation_id: String,

    /// Parent context (for nested operations).
    parent: Option<Arc<SecurityContext>>,

    /// Additional metadata.
    pub metadata: HashMap<String, serde_json::Value>,
}

impl SecurityContext {
    /// Create a new security context.
    pub fn new(identity: Identity) -> Self {
        Self {
            identity,
            session_id: None,
            created_at: Instant::now(),
            auth_method: None,
            authenticated: false,
            correlation_id: Uuid::new_v4().to_string(),
            parent: None,
            metadata: HashMap::new(),
        }
    }

    /// Create an unauthenticated context.
    pub fn anonymous() -> Self {
        Self::new(Identity::new("anonymous"))
    }

    /// Create a system context.
    pub fn system() -> Self {
        let mut ctx = Self::new(Identity::system());
        ctx.authenticated = true;
        ctx.auth_method = Some("system".to_string());
        ctx
    }

    /// Set session ID.
    pub fn with_session(mut self, session_id: impl Into<String>) -> Self {
        self.session_id = Some(session_id.into());
        self
    }

    /// Set authentication method.
    pub fn with_auth_method(mut self, method: impl Into<String>) -> Self {
        self.auth_method = Some(method.into());
        self.authenticated = true;
        self
    }

    /// Set correlation ID.
    pub fn with_correlation_id(mut self, id: impl Into<String>) -> Self {
        self.correlation_id = id.into();
        self
    }

    /// Mark as authenticated.
    pub fn authenticate(mut self) -> Self {
        self.authenticated = true;
        self
    }

    /// Add metadata.
    pub fn with_metadata(
        mut self,
        key: impl Into<String>,
        value: serde_json::Value,
    ) -> Self {
        self.metadata.insert(key.into(), value);
        self
    }

    /// Get metadata.
    pub fn get_metadata(&self, key: &str) -> Option<&serde_json::Value> {
        self.metadata.get(key)
    }

    /// Create a child context for nested operations.
    pub fn child(&self, identity: Identity) -> Self {
        Self {
            identity,
            session_id: self.session_id.clone(),
            created_at: Instant::now(),
            auth_method: self.auth_method.clone(),
            authenticated: self.authenticated,
            correlation_id: self.correlation_id.clone(),
            parent: Some(Arc::new(self.clone())),
            metadata: HashMap::new(),
        }
    }

    /// Create a child context preserving identity.
    pub fn nested(&self) -> Self {
        Self {
            identity: self.identity.clone(),
            session_id: self.session_id.clone(),
            created_at: Instant::now(),
            auth_method: self.auth_method.clone(),
            authenticated: self.authenticated,
            correlation_id: Uuid::new_v4().to_string(),
            parent: Some(Arc::new(self.clone())),
            metadata: HashMap::new(),
        }
    }

    /// Get the parent context.
    pub fn parent(&self) -> Option<&SecurityContext> {
        self.parent.as_ref().map(|p| p.as_ref())
    }

    /// Get the root context.
    pub fn root(&self) -> &SecurityContext {
        match &self.parent {
            Some(p) => p.root(),
            None => self,
        }
    }

    /// Get context age.
    pub fn age(&self) -> std::time::Duration {
        self.created_at.elapsed()
    }

    /// Check if the context is stale (older than given duration).
    pub fn is_stale(&self, max_age: std::time::Duration) -> bool {
        self.age() > max_age
    }

    /// Get identity name for logging.
    pub fn identity_name(&self) -> &str {
        &self.identity.name
    }

    /// Check if this is a system context.
    pub fn is_system(&self) -> bool {
        self.identity.is_system()
    }
}

impl Default for SecurityContext {
    fn default() -> Self {
        Self::anonymous()
    }
}

/// Builder for security contexts.
#[derive(Debug, Default)]
pub struct SecurityContextBuilder {
    identity: Option<Identity>,
    session_id: Option<String>,
    auth_method: Option<String>,
    authenticated: bool,
    correlation_id: Option<String>,
    metadata: HashMap<String, serde_json::Value>,
}

impl SecurityContextBuilder {
    /// Create a new builder.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set identity.
    pub fn identity(mut self, identity: Identity) -> Self {
        self.identity = Some(identity);
        self
    }

    /// Set identity from name.
    pub fn user(mut self, name: impl Into<String>) -> Self {
        self.identity = Some(Identity::new(name));
        self
    }

    /// Set node identity.
    pub fn node(mut self, name: impl Into<String>) -> Self {
        self.identity = Some(Identity::node(name));
        self
    }

    /// Set session ID.
    pub fn session(mut self, session_id: impl Into<String>) -> Self {
        self.session_id = Some(session_id.into());
        self
    }

    /// Set auth method.
    pub fn auth_method(mut self, method: impl Into<String>) -> Self {
        self.auth_method = Some(method.into());
        self.authenticated = true;
        self
    }

    /// Mark as authenticated.
    pub fn authenticated(mut self) -> Self {
        self.authenticated = true;
        self
    }

    /// Set correlation ID.
    pub fn correlation_id(mut self, id: impl Into<String>) -> Self {
        self.correlation_id = Some(id.into());
        self
    }

    /// Add metadata.
    pub fn metadata(mut self, key: impl Into<String>, value: serde_json::Value) -> Self {
        self.metadata.insert(key.into(), value);
        self
    }

    /// Build the context.
    pub fn build(self) -> SecurityContext {
        let mut ctx = SecurityContext::new(
            self.identity.unwrap_or_else(|| Identity::new("anonymous")),
        );

        if let Some(session_id) = self.session_id {
            ctx.session_id = Some(session_id);
        }

        if let Some(auth_method) = self.auth_method {
            ctx.auth_method = Some(auth_method);
        }

        ctx.authenticated = self.authenticated;

        if let Some(correlation_id) = self.correlation_id {
            ctx.correlation_id = correlation_id;
        }

        ctx.metadata = self.metadata;
        ctx
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_identity_creation() {
        let identity = Identity::new("robot_operator");
        assert_eq!(identity.name, "robot_operator");
        assert!(identity.is_user());
        assert!(!identity.is_system());
    }

    #[test]
    fn test_system_identity() {
        let identity = Identity::system();
        assert!(identity.is_system());
        assert!(!identity.is_user());
    }

    #[test]
    fn test_node_identity() {
        let identity = Identity::node("robot_controller");
        assert!(identity.is_node());
        assert!(!identity.is_user());
    }

    #[test]
    fn test_identity_attributes() {
        let identity = Identity::new("user1")
            .with_attribute("department", "engineering")
            .with_attribute("clearance", "high");

        assert_eq!(identity.get_attribute("department"), Some("engineering"));
        assert_eq!(identity.get_attribute("clearance"), Some("high"));
        assert_eq!(identity.get_attribute("unknown"), None);
    }

    #[test]
    fn test_security_context() {
        let ctx = SecurityContext::new(Identity::new("user1"))
            .with_session("session123")
            .with_auth_method("token")
            .with_metadata("request_id", serde_json::json!("req-456"));

        assert_eq!(ctx.identity_name(), "user1");
        assert_eq!(ctx.session_id, Some("session123".to_string()));
        assert!(ctx.authenticated);
        assert!(!ctx.is_system());
    }

    #[test]
    fn test_anonymous_context() {
        let ctx = SecurityContext::anonymous();
        assert_eq!(ctx.identity_name(), "anonymous");
        assert!(!ctx.authenticated);
    }

    #[test]
    fn test_system_context() {
        let ctx = SecurityContext::system();
        assert!(ctx.is_system());
        assert!(ctx.authenticated);
    }

    #[test]
    fn test_child_context() {
        let parent = SecurityContext::new(Identity::new("parent"))
            .with_session("session123")
            .authenticate();

        let child = parent.child(Identity::new("child"));

        assert_eq!(child.identity_name(), "child");
        assert_eq!(child.session_id, Some("session123".to_string()));
        assert!(child.authenticated);
        assert!(child.parent().is_some());
        assert_eq!(child.root().identity_name(), "parent");
    }

    #[test]
    fn test_nested_context() {
        let original = SecurityContext::new(Identity::new("user1"));
        let nested = original.nested();

        assert_eq!(nested.identity_name(), "user1");
        assert!(nested.parent().is_some());
        assert_ne!(nested.correlation_id, original.correlation_id);
    }

    #[test]
    fn test_context_builder() {
        let ctx = SecurityContextBuilder::new()
            .user("operator1")
            .session("sess-123")
            .auth_method("certificate")
            .metadata("source", serde_json::json!("ros2"))
            .build();

        assert_eq!(ctx.identity_name(), "operator1");
        assert_eq!(ctx.session_id, Some("sess-123".to_string()));
        assert!(ctx.authenticated);
        assert_eq!(
            ctx.get_metadata("source"),
            Some(&serde_json::json!("ros2"))
        );
    }

    #[test]
    fn test_context_age() {
        let ctx = SecurityContext::anonymous();
        std::thread::sleep(std::time::Duration::from_millis(10));
        assert!(ctx.age() >= std::time::Duration::from_millis(10));
    }

    #[test]
    fn test_context_staleness() {
        let ctx = SecurityContext::anonymous();
        std::thread::sleep(std::time::Duration::from_millis(10));

        assert!(!ctx.is_stale(std::time::Duration::from_secs(1)));
        assert!(ctx.is_stale(std::time::Duration::from_millis(5)));
    }
}
