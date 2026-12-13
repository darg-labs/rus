//! Core types for the skill system.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Unique identifier for a skill invocation.
pub type SkillId = Uuid;

/// Safety level classification for skills.
///
/// Determines what authorization and safeguards are required before execution.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum SafetyLevel {
    /// Read-only operations that cannot affect the world.
    /// Examples: get_battery_level, get_location, list_objects
    #[default]
    ReadOnly,

    /// Low-risk operations with minimal consequences.
    /// Examples: speak, set_led_color, play_sound
    LowRisk,

    /// High-risk operations that affect the physical world.
    /// Examples: navigate_to, pick_object, open_door
    HighRisk,

    /// Critical operations requiring explicit authorization.
    /// Examples: emergency_stop, self_destruct, modify_safety_params
    Critical,
}

impl SafetyLevel {
    /// Check if this level requires authorization before execution.
    pub fn requires_authorization(&self) -> bool {
        matches!(self, SafetyLevel::Critical)
    }

    /// Check if this level requires confirmation before execution.
    pub fn requires_confirmation(&self) -> bool {
        matches!(self, SafetyLevel::HighRisk | SafetyLevel::Critical)
    }

    /// Get the numeric priority (higher = more restricted).
    pub fn priority(&self) -> u8 {
        match self {
            SafetyLevel::ReadOnly => 0,
            SafetyLevel::LowRisk => 1,
            SafetyLevel::HighRisk => 2,
            SafetyLevel::Critical => 3,
        }
    }
}

impl std::fmt::Display for SafetyLevel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SafetyLevel::ReadOnly => write!(f, "read_only"),
            SafetyLevel::LowRisk => write!(f, "low_risk"),
            SafetyLevel::HighRisk => write!(f, "high_risk"),
            SafetyLevel::Critical => write!(f, "critical"),
        }
    }
}

/// Metadata about a registered skill.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillMetadata {
    /// Unique skill name (used for invocation).
    pub name: String,

    /// Human-readable description.
    pub description: String,

    /// Safety level classification.
    pub safety_level: SafetyLevel,

    /// Version string (semver).
    pub version: String,

    /// Category for grouping (e.g., "navigation", "manipulation").
    pub category: Option<String>,

    /// Tags for discovery.
    pub tags: Vec<String>,

    /// Expected execution duration hint.
    pub timeout_hint: Option<std::time::Duration>,

    /// Whether the skill supports cancellation.
    pub cancellable: bool,

    /// Whether the skill publishes progress feedback.
    pub has_feedback: bool,

    /// ROS action name if bridged.
    pub ros_action: Option<String>,
}

impl SkillMetadata {
    /// Create new skill metadata with required fields.
    pub fn new(name: impl Into<String>, description: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            description: description.into(),
            safety_level: SafetyLevel::default(),
            version: "1.0.0".to_string(),
            category: None,
            tags: Vec::new(),
            timeout_hint: None,
            cancellable: true,
            has_feedback: false,
            ros_action: None,
        }
    }

    /// Set the safety level.
    pub fn with_safety_level(mut self, level: SafetyLevel) -> Self {
        self.safety_level = level;
        self
    }

    /// Set the version.
    pub fn with_version(mut self, version: impl Into<String>) -> Self {
        self.version = version.into();
        self
    }

    /// Set the category.
    pub fn with_category(mut self, category: impl Into<String>) -> Self {
        self.category = Some(category.into());
        self
    }

    /// Add tags.
    pub fn with_tags(mut self, tags: Vec<String>) -> Self {
        self.tags = tags;
        self
    }

    /// Set timeout hint.
    pub fn with_timeout(mut self, timeout: std::time::Duration) -> Self {
        self.timeout_hint = Some(timeout);
        self
    }

    /// Set cancellable flag.
    pub fn with_cancellable(mut self, cancellable: bool) -> Self {
        self.cancellable = cancellable;
        self
    }

    /// Set feedback flag.
    pub fn with_feedback(mut self, has_feedback: bool) -> Self {
        self.has_feedback = has_feedback;
        self
    }

    /// Set ROS action name for bridging.
    pub fn with_ros_action(mut self, action: impl Into<String>) -> Self {
        self.ros_action = Some(action.into());
        self
    }
}

/// Execution options for skill invocation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionOptions {
    /// Override the default timeout.
    pub timeout: Option<std::time::Duration>,

    /// Skip confirmation for high-risk skills.
    pub skip_confirmation: bool,

    /// Authorization token for critical skills.
    pub authorization_token: Option<String>,

    /// Dry run mode (validate but don't execute).
    pub dry_run: bool,

    /// Priority level (higher = more urgent).
    pub priority: u8,

    /// Request ID for tracing.
    pub request_id: Option<String>,
}

impl Default for ExecutionOptions {
    fn default() -> Self {
        Self {
            timeout: None,
            skip_confirmation: false,
            authorization_token: None,
            dry_run: false,
            priority: 0,
            request_id: None,
        }
    }
}

impl ExecutionOptions {
    /// Create new execution options.
    pub fn new() -> Self {
        Self::default()
    }

    /// Set timeout.
    pub fn with_timeout(mut self, timeout: std::time::Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// Set dry run mode.
    pub fn dry_run(mut self) -> Self {
        self.dry_run = true;
        self
    }

    /// Set authorization token.
    pub fn with_authorization(mut self, token: impl Into<String>) -> Self {
        self.authorization_token = Some(token.into());
        self
    }

    /// Set priority.
    pub fn with_priority(mut self, priority: u8) -> Self {
        self.priority = priority;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_safety_level_ordering() {
        assert!(SafetyLevel::ReadOnly.priority() < SafetyLevel::LowRisk.priority());
        assert!(SafetyLevel::LowRisk.priority() < SafetyLevel::HighRisk.priority());
        assert!(SafetyLevel::HighRisk.priority() < SafetyLevel::Critical.priority());
    }

    #[test]
    fn test_safety_level_authorization() {
        assert!(!SafetyLevel::ReadOnly.requires_authorization());
        assert!(!SafetyLevel::LowRisk.requires_authorization());
        assert!(!SafetyLevel::HighRisk.requires_authorization());
        assert!(SafetyLevel::Critical.requires_authorization());
    }

    #[test]
    fn test_safety_level_confirmation() {
        assert!(!SafetyLevel::ReadOnly.requires_confirmation());
        assert!(!SafetyLevel::LowRisk.requires_confirmation());
        assert!(SafetyLevel::HighRisk.requires_confirmation());
        assert!(SafetyLevel::Critical.requires_confirmation());
    }

    #[test]
    fn test_skill_metadata_builder() {
        let meta = SkillMetadata::new("navigate_to", "Navigate to a location")
            .with_safety_level(SafetyLevel::HighRisk)
            .with_category("navigation")
            .with_tags(vec!["motion".to_string(), "autonomous".to_string()])
            .with_feedback(true)
            .with_timeout(std::time::Duration::from_secs(60));

        assert_eq!(meta.name, "navigate_to");
        assert_eq!(meta.safety_level, SafetyLevel::HighRisk);
        assert_eq!(meta.category, Some("navigation".to_string()));
        assert!(meta.has_feedback);
    }
}
