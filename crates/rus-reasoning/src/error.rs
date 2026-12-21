//! Error types for the reasoning module.

use thiserror::Error;

/// Result type for reasoning operations.
pub type ReasoningResult<T> = Result<T, ReasoningError>;

/// Errors that can occur in reasoning operations.
#[derive(Debug, Error)]
pub enum ReasoningError {
    /// LLM provider error.
    #[error("LLM provider error: {0}")]
    ProviderError(String),

    /// Rate limit exceeded.
    #[error("Rate limit exceeded, retry after {retry_after_secs} seconds")]
    RateLimited { retry_after_secs: u64 },

    /// Authentication failed.
    #[error("Authentication failed: {0}")]
    AuthenticationFailed(String),

    /// Invalid request.
    #[error("Invalid request: {0}")]
    InvalidRequest(String),

    /// Tool call failed.
    #[error("Tool call failed: {tool_name} - {reason}")]
    ToolCallFailed { tool_name: String, reason: String },

    /// Tool not found.
    #[error("Tool not found: {0}")]
    ToolNotFound(String),

    /// Invalid tool arguments.
    #[error("Invalid tool arguments for {tool_name}: {reason}")]
    InvalidToolArguments { tool_name: String, reason: String },

    /// Skill execution failed.
    #[error("Skill execution failed: {0}")]
    SkillExecutionFailed(String),

    /// Security violation.
    #[error("Security violation: {0}")]
    SecurityViolation(String),

    /// Authorization denied.
    #[error("Authorization denied: {0}")]
    AuthorizationDenied(String),

    /// Conversation not found.
    #[error("Conversation not found: {0}")]
    ConversationNotFound(String),

    /// Context limit exceeded.
    #[error("Context limit exceeded: {used} tokens used, {limit} allowed")]
    ContextLimitExceeded { used: usize, limit: usize },

    /// Timeout.
    #[error("Request timed out after {0} seconds")]
    Timeout(u64),

    /// Network error.
    #[error("Network error: {0}")]
    NetworkError(String),

    /// Serialization error.
    #[error("Serialization error: {0}")]
    SerializationError(String),

    /// Configuration error.
    #[error("Configuration error: {0}")]
    ConfigError(String),

    /// Content filtered.
    #[error("Content was filtered by safety systems")]
    ContentFiltered,

    /// Maximum iterations exceeded.
    #[error("Maximum iterations exceeded: {max} iterations")]
    MaxIterationsExceeded { max: usize },

    /// Internal error.
    #[error("Internal error: {0}")]
    Internal(String),
}

impl ReasoningError {
    /// Check if the error is retryable.
    pub fn is_retryable(&self) -> bool {
        matches!(
            self,
            ReasoningError::RateLimited { .. }
                | ReasoningError::Timeout(_)
                | ReasoningError::NetworkError(_)
        )
    }

    /// Check if this is a security-related error.
    pub fn is_security_error(&self) -> bool {
        matches!(
            self,
            ReasoningError::SecurityViolation(_)
                | ReasoningError::AuthorizationDenied(_)
                | ReasoningError::AuthenticationFailed(_)
        )
    }

    /// Get suggested retry delay in seconds.
    pub fn retry_delay(&self) -> Option<u64> {
        match self {
            ReasoningError::RateLimited { retry_after_secs } => Some(*retry_after_secs),
            ReasoningError::NetworkError(_) => Some(1),
            ReasoningError::Timeout(_) => Some(5),
            _ => None,
        }
    }
}

impl From<reqwest::Error> for ReasoningError {
    fn from(err: reqwest::Error) -> Self {
        if err.is_timeout() {
            ReasoningError::Timeout(30)
        } else if err.is_connect() {
            ReasoningError::NetworkError(format!("Connection failed: {}", err))
        } else {
            ReasoningError::NetworkError(err.to_string())
        }
    }
}

impl From<serde_json::Error> for ReasoningError {
    fn from(err: serde_json::Error) -> Self {
        ReasoningError::SerializationError(err.to_string())
    }
}

impl From<rus_skills::SkillError> for ReasoningError {
    fn from(err: rus_skills::SkillError) -> Self {
        ReasoningError::SkillExecutionFailed(err.to_string())
    }
}

impl From<rus_security::SecurityError> for ReasoningError {
    fn from(err: rus_security::SecurityError) -> Self {
        match err {
            rus_security::SecurityError::AuthorizationDenied(msg) => {
                ReasoningError::AuthorizationDenied(msg)
            }
            rus_security::SecurityError::AuthenticationFailed(msg) => {
                ReasoningError::AuthenticationFailed(msg)
            }
            _ => ReasoningError::SecurityViolation(err.to_string()),
        }
    }
}
