//! Error types for the skill system.

use thiserror::Error;

/// Result type for skill operations.
pub type SkillResult<T = serde_json::Value> = Result<T, SkillError>;

/// Errors that can occur during skill execution.
#[derive(Debug, Error)]
pub enum SkillError {
    /// Skill not found in registry.
    #[error("Skill not found: {0}")]
    NotFound(String),

    /// Skill execution failed.
    #[error("Skill execution failed: {0}")]
    ExecutionFailed(String),

    /// Skill was cancelled.
    #[error("Skill cancelled")]
    Cancelled,

    /// Skill timed out.
    #[error("Skill timed out after {0:?}")]
    Timeout(std::time::Duration),

    /// Invalid input parameters.
    #[error("Invalid input: {0}")]
    InvalidInput(String),

    /// Precondition not met.
    #[error("Precondition not met: {0}")]
    PreconditionFailed(String),

    /// Postcondition not met.
    #[error("Postcondition not met: {0}")]
    PostconditionFailed(String),

    /// Safety check failed.
    #[error("Safety check failed: {0}")]
    SafetyViolation(String),

    /// Authorization required.
    #[error("Authorization required for {level:?} skill: {reason}")]
    AuthorizationRequired {
        level: crate::types::SafetyLevel,
        reason: String,
    },

    /// Plan validation failed.
    #[error("Plan validation failed: {0}")]
    PlanValidationFailed(String),

    /// Plan step failed.
    #[error("Plan step '{step}' failed: {reason}")]
    PlanStepFailed { step: String, reason: String },

    /// Skill already registered.
    #[error("Skill already registered: {0}")]
    AlreadyRegistered(String),

    /// Internal error.
    #[error("Internal error: {0}")]
    Internal(String),

    /// Serialization error.
    #[error("Serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
}

impl SkillError {
    /// Check if this error is recoverable.
    pub fn is_recoverable(&self) -> bool {
        matches!(
            self,
            SkillError::Timeout(_)
                | SkillError::PreconditionFailed(_)
                | SkillError::Cancelled
        )
    }

    /// Check if this is a safety-related error.
    pub fn is_safety_related(&self) -> bool {
        matches!(
            self,
            SkillError::SafetyViolation(_) | SkillError::AuthorizationRequired { .. }
        )
    }
}
