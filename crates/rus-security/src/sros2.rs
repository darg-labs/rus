//! SROS2 configuration loading and policy management.
//!
//! This module provides support for loading ROS 2 SROS2 governance
//! and permissions policies.

use crate::error::{SecurityError, SecurityResult};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use tracing::{debug, info, warn};

/// SROS2 configuration containing governance and permissions.
#[derive(Debug, Clone, Default)]
pub struct Sros2Config {
    /// Governance policy.
    pub governance: GovernancePolicy,

    /// Per-node permissions.
    pub permissions: HashMap<String, Sros2Permissions>,

    /// Whether security is enabled.
    pub enabled: bool,

    /// Path to the keystore.
    pub keystore_path: Option<String>,
}

impl Sros2Config {
    /// Create a new SROS2 configuration.
    pub fn new() -> Self {
        Self::default()
    }

    /// Enable security.
    pub fn with_security_enabled(mut self) -> Self {
        self.enabled = true;
        self
    }

    /// Set keystore path.
    pub fn with_keystore(mut self, path: impl Into<String>) -> Self {
        self.keystore_path = Some(path.into());
        self
    }

    /// Load configuration from a directory.
    pub fn load_from_directory(path: impl AsRef<Path>) -> SecurityResult<Self> {
        let path = path.as_ref();

        if !path.exists() {
            return Err(SecurityError::Sros2ConfigError(format!(
                "SROS2 directory does not exist: {}",
                path.display()
            )));
        }

        let mut config = Self::new().with_security_enabled();
        config.keystore_path = Some(path.to_string_lossy().to_string());

        // Load governance policy
        let governance_path = path.join("governance.xml");
        if governance_path.exists() {
            config.governance = GovernancePolicy::load(&governance_path)?;
            info!(path = %governance_path.display(), "Loaded governance policy");
        } else {
            debug!("No governance.xml found, using defaults");
        }

        // Load permissions for each node
        let permissions_dir = path.join("permissions");
        if permissions_dir.exists() && permissions_dir.is_dir() {
            for entry in std::fs::read_dir(&permissions_dir).map_err(SecurityError::IoError)? {
                let entry = entry.map_err(SecurityError::IoError)?;
                let file_path = entry.path();

                if file_path.extension().map(|e| e == "xml").unwrap_or(false) {
                    if let Some(node_name) = file_path.file_stem() {
                        let node_name = node_name.to_string_lossy().to_string();
                        match Sros2Permissions::load(&file_path) {
                            Ok(perms) => {
                                info!(node = %node_name, "Loaded permissions");
                                config.permissions.insert(node_name, perms);
                            }
                            Err(e) => {
                                warn!(node = %node_name, error = %e, "Failed to load permissions");
                            }
                        }
                    }
                }
            }
        }

        Ok(config)
    }

    /// Load from environment variables.
    pub fn from_env() -> SecurityResult<Self> {
        let enabled = std::env::var("ROS_SECURITY_ENABLE")
            .map(|v| v == "true" || v == "1")
            .unwrap_or(false);

        if !enabled {
            return Ok(Self::new());
        }

        let keystore = std::env::var("ROS_SECURITY_KEYSTORE").ok();

        if let Some(ref path) = keystore {
            Self::load_from_directory(path)
        } else {
            Ok(Self::new()
                .with_security_enabled()
                .with_keystore(keystore.unwrap_or_default()))
        }
    }

    /// Get permissions for a node.
    pub fn get_permissions(&self, node_name: &str) -> Option<&Sros2Permissions> {
        self.permissions.get(node_name)
    }

    /// Check if a topic is allowed for a node.
    pub fn is_topic_allowed(
        &self,
        node_name: &str,
        topic: &str,
        access: TopicAccess,
    ) -> bool {
        if !self.enabled {
            return true;
        }

        if let Some(perms) = self.permissions.get(node_name) {
            perms.is_topic_allowed(topic, access)
        } else {
            // Default deny if no permissions found
            self.governance.default_policy == DefaultPolicy::Allow
        }
    }

    /// Check if a service is allowed for a node.
    pub fn is_service_allowed(
        &self,
        node_name: &str,
        service: &str,
        access: ServiceAccess,
    ) -> bool {
        if !self.enabled {
            return true;
        }

        if let Some(perms) = self.permissions.get(node_name) {
            perms.is_service_allowed(service, access)
        } else {
            self.governance.default_policy == DefaultPolicy::Allow
        }
    }

    /// Check if an action is allowed for a node.
    pub fn is_action_allowed(
        &self,
        node_name: &str,
        action: &str,
        access: ActionAccess,
    ) -> bool {
        if !self.enabled {
            return true;
        }

        if let Some(perms) = self.permissions.get(node_name) {
            perms.is_action_allowed(action, access)
        } else {
            self.governance.default_policy == DefaultPolicy::Allow
        }
    }
}

/// Governance policy for the entire system.
#[derive(Debug, Clone, Default)]
pub struct GovernancePolicy {
    /// Default access policy.
    pub default_policy: DefaultPolicy,

    /// Domain access rules.
    pub domain_rules: Vec<DomainRule>,

    /// Topic rules.
    pub topic_rules: Vec<TopicRule>,

    /// Protection kind for discovery.
    pub discovery_protection: ProtectionKind,

    /// Protection kind for liveliness.
    pub liveliness_protection: ProtectionKind,
}

impl GovernancePolicy {
    /// Load governance policy from an XML file.
    pub fn load(path: impl AsRef<Path>) -> SecurityResult<Self> {
        let path = path.as_ref();
        let content = std::fs::read_to_string(path).map_err(SecurityError::IoError)?;

        // Simple XML parsing for governance
        // In production, use a proper XML parser
        let mut policy = Self::default();

        if content.contains("<allow_unauthenticated_participants>true") {
            policy.default_policy = DefaultPolicy::Allow;
        }

        if content.contains("<enable_discovery_protection>true") {
            policy.discovery_protection = ProtectionKind::Encrypt;
        }

        if content.contains("<enable_liveliness_protection>true") {
            policy.liveliness_protection = ProtectionKind::Sign;
        }

        Ok(policy)
    }
}

/// Default access policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DefaultPolicy {
    /// Allow access by default.
    Allow,
    /// Deny access by default.
    #[default]
    Deny,
}

/// Protection kind for data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ProtectionKind {
    /// No protection.
    #[default]
    None,
    /// Sign data.
    Sign,
    /// Encrypt data.
    Encrypt,
    /// Sign and encrypt data.
    SignAndEncrypt,
}

/// Domain access rule.
#[derive(Debug, Clone)]
pub struct DomainRule {
    /// Domain IDs this rule applies to.
    pub domains: Vec<u32>,

    /// Whether to allow unauthenticated participants.
    pub allow_unauthenticated: bool,
}

/// Topic-level access rule.
#[derive(Debug, Clone)]
pub struct TopicRule {
    /// Topic name pattern.
    pub topic_pattern: String,

    /// Whether discovery is protected.
    pub enable_discovery_protection: bool,

    /// Data protection kind.
    pub data_protection: ProtectionKind,
}

/// SROS2 permissions for a node.
#[derive(Debug, Clone, Default)]
pub struct Sros2Permissions {
    /// Node name.
    pub node_name: String,

    /// Allowed topics for publishing.
    pub publish_topics: Vec<TopicPermission>,

    /// Allowed topics for subscribing.
    pub subscribe_topics: Vec<TopicPermission>,

    /// Allowed services to call.
    pub call_services: Vec<ServicePermission>,

    /// Allowed services to provide.
    pub provide_services: Vec<ServicePermission>,

    /// Allowed actions to call.
    pub call_actions: Vec<ActionPermission>,

    /// Allowed actions to provide.
    pub provide_actions: Vec<ActionPermission>,
}

impl Sros2Permissions {
    /// Create new permissions for a node.
    pub fn new(node_name: impl Into<String>) -> Self {
        Self {
            node_name: node_name.into(),
            ..Default::default()
        }
    }

    /// Load permissions from an XML file.
    pub fn load(path: impl AsRef<Path>) -> SecurityResult<Self> {
        let path = path.as_ref();
        let content = std::fs::read_to_string(path).map_err(SecurityError::IoError)?;

        let node_name = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "unknown".to_string());

        let mut perms = Self::new(node_name);

        // Simple pattern-based parsing
        // In production, use a proper XML parser
        for line in content.lines() {
            let line = line.trim();

            if line.contains("<topic>") {
                if let Some(topic) = extract_element(line, "topic") {
                    // Determine if publish or subscribe based on context
                    // This is simplified - real implementation would track context
                    perms.publish_topics.push(TopicPermission {
                        pattern: topic.clone(),
                        allow: true,
                    });
                    perms.subscribe_topics.push(TopicPermission {
                        pattern: topic,
                        allow: true,
                    });
                }
            } else if line.contains("<service>") {
                if let Some(service) = extract_element(line, "service") {
                    perms.call_services.push(ServicePermission {
                        pattern: service.clone(),
                        allow: true,
                    });
                    perms.provide_services.push(ServicePermission {
                        pattern: service,
                        allow: true,
                    });
                }
            } else if line.contains("<action>") {
                if let Some(action) = extract_element(line, "action") {
                    perms.call_actions.push(ActionPermission {
                        pattern: action.clone(),
                        allow: true,
                    });
                    perms.provide_actions.push(ActionPermission {
                        pattern: action,
                        allow: true,
                    });
                }
            }
        }

        Ok(perms)
    }

    /// Allow publishing to a topic.
    pub fn allow_publish(mut self, pattern: impl Into<String>) -> Self {
        self.publish_topics.push(TopicPermission {
            pattern: pattern.into(),
            allow: true,
        });
        self
    }

    /// Allow subscribing to a topic.
    pub fn allow_subscribe(mut self, pattern: impl Into<String>) -> Self {
        self.subscribe_topics.push(TopicPermission {
            pattern: pattern.into(),
            allow: true,
        });
        self
    }

    /// Allow calling a service.
    pub fn allow_call_service(mut self, pattern: impl Into<String>) -> Self {
        self.call_services.push(ServicePermission {
            pattern: pattern.into(),
            allow: true,
        });
        self
    }

    /// Allow providing a service.
    pub fn allow_provide_service(mut self, pattern: impl Into<String>) -> Self {
        self.provide_services.push(ServicePermission {
            pattern: pattern.into(),
            allow: true,
        });
        self
    }

    /// Check if topic access is allowed.
    pub fn is_topic_allowed(&self, topic: &str, access: TopicAccess) -> bool {
        let permissions = match access {
            TopicAccess::Publish => &self.publish_topics,
            TopicAccess::Subscribe => &self.subscribe_topics,
        };

        permissions.iter().any(|p| p.allow && matches_pattern(&p.pattern, topic))
    }

    /// Check if service access is allowed.
    pub fn is_service_allowed(&self, service: &str, access: ServiceAccess) -> bool {
        let permissions = match access {
            ServiceAccess::Call => &self.call_services,
            ServiceAccess::Provide => &self.provide_services,
        };

        permissions.iter().any(|p| p.allow && matches_pattern(&p.pattern, service))
    }

    /// Check if action access is allowed.
    pub fn is_action_allowed(&self, action: &str, access: ActionAccess) -> bool {
        let permissions = match access {
            ActionAccess::Call => &self.call_actions,
            ActionAccess::Provide => &self.provide_actions,
        };

        permissions.iter().any(|p| p.allow && matches_pattern(&p.pattern, action))
    }
}

/// Topic permission entry.
#[derive(Debug, Clone)]
pub struct TopicPermission {
    /// Topic name pattern (supports * wildcard).
    pub pattern: String,
    /// Whether access is allowed.
    pub allow: bool,
}

/// Service permission entry.
#[derive(Debug, Clone)]
pub struct ServicePermission {
    /// Service name pattern.
    pub pattern: String,
    /// Whether access is allowed.
    pub allow: bool,
}

/// Action permission entry.
#[derive(Debug, Clone)]
pub struct ActionPermission {
    /// Action name pattern.
    pub pattern: String,
    /// Whether access is allowed.
    pub allow: bool,
}

/// Topic access type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TopicAccess {
    /// Publishing to topic.
    Publish,
    /// Subscribing to topic.
    Subscribe,
}

/// Service access type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceAccess {
    /// Calling a service.
    Call,
    /// Providing a service.
    Provide,
}

/// Action access type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionAccess {
    /// Calling an action.
    Call,
    /// Providing an action.
    Provide,
}

/// SROS2 policy builder.
#[derive(Debug, Clone, Default)]
pub struct Sros2Policy {
    /// Domain ID.
    pub domain_id: u32,

    /// Node permissions.
    pub nodes: Vec<Sros2Permissions>,

    /// Governance policy.
    pub governance: GovernancePolicy,
}

impl Sros2Policy {
    /// Create a new policy for a domain.
    pub fn new(domain_id: u32) -> Self {
        Self {
            domain_id,
            ..Default::default()
        }
    }

    /// Add node permissions.
    pub fn with_node(mut self, permissions: Sros2Permissions) -> Self {
        self.nodes.push(permissions);
        self
    }

    /// Set governance policy.
    pub fn with_governance(mut self, governance: GovernancePolicy) -> Self {
        self.governance = governance;
        self
    }

    /// Convert to SROS2 config.
    pub fn into_config(self) -> Sros2Config {
        let mut config = Sros2Config::new().with_security_enabled();
        config.governance = self.governance;

        for node in self.nodes {
            config.permissions.insert(node.node_name.clone(), node);
        }

        config
    }
}

/// Helper to extract an XML element value.
fn extract_element(line: &str, element: &str) -> Option<String> {
    let start_tag = format!("<{}>", element);
    let end_tag = format!("</{}>", element);

    if let Some(start) = line.find(&start_tag) {
        if let Some(end) = line.find(&end_tag) {
            let value_start = start + start_tag.len();
            if value_start < end {
                return Some(line[value_start..end].to_string());
            }
        }
    }
    None
}

/// Check if a name matches a pattern with wildcard support.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_pattern_matching() {
        assert!(matches_pattern("*", "/any/topic"));
        assert!(matches_pattern("/cmd_vel", "/cmd_vel"));
        assert!(!matches_pattern("/cmd_vel", "/odom"));
        assert!(matches_pattern("/robot/*", "/robot/sensors"));
        assert!(!matches_pattern("/robot/*", "/other/topic"));
        assert!(matches_pattern("*_status", "battery_status"));
    }

    #[test]
    fn test_permissions_builder() {
        let perms = Sros2Permissions::new("my_node")
            .allow_publish("/cmd_vel")
            .allow_subscribe("/odom")
            .allow_call_service("/get_map");

        assert!(perms.is_topic_allowed("/cmd_vel", TopicAccess::Publish));
        assert!(!perms.is_topic_allowed("/cmd_vel", TopicAccess::Subscribe));
        assert!(perms.is_topic_allowed("/odom", TopicAccess::Subscribe));
        assert!(perms.is_service_allowed("/get_map", ServiceAccess::Call));
    }

    #[test]
    fn test_config_security_disabled() {
        let config = Sros2Config::new();
        assert!(!config.enabled);

        // When disabled, all access is allowed
        assert!(config.is_topic_allowed("any_node", "/any/topic", TopicAccess::Publish));
        assert!(config.is_service_allowed("any_node", "/any/service", ServiceAccess::Call));
    }

    #[test]
    fn test_config_with_permissions() {
        let mut config = Sros2Config::new().with_security_enabled();

        let perms = Sros2Permissions::new("robot")
            .allow_publish("/cmd_vel")
            .allow_subscribe("/odom");

        config.permissions.insert("robot".to_string(), perms);

        assert!(config.is_topic_allowed("robot", "/cmd_vel", TopicAccess::Publish));
        assert!(!config.is_topic_allowed("robot", "/cmd_vel", TopicAccess::Subscribe));

        // Unknown node with default deny
        assert!(!config.is_topic_allowed("unknown", "/any", TopicAccess::Publish));
    }

    #[test]
    fn test_policy_builder() {
        let policy = Sros2Policy::new(0)
            .with_node(
                Sros2Permissions::new("talker")
                    .allow_publish("/chatter")
            )
            .with_node(
                Sros2Permissions::new("listener")
                    .allow_subscribe("/chatter")
            );

        let config = policy.into_config();

        assert!(config.enabled);
        assert!(config.is_topic_allowed("talker", "/chatter", TopicAccess::Publish));
        assert!(config.is_topic_allowed("listener", "/chatter", TopicAccess::Subscribe));
    }

    #[test]
    fn test_from_env_disabled() {
        // Clear the env var to ensure security is disabled
        std::env::remove_var("ROS_SECURITY_ENABLE");

        let config = Sros2Config::from_env().unwrap();
        assert!(!config.enabled);
    }
}
