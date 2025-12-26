//! Error types for learning operations.

use thiserror::Error;

/// Result type for learning operations.
pub type LearningResult<T> = Result<T, LearningError>;

/// Errors that can occur during learning operations.
#[derive(Debug, Error)]
pub enum LearningError {
    /// Storage error.
    #[error("Storage error: {message}")]
    Storage { message: String },

    /// Episode not found.
    #[error("Episode not found: {id}")]
    EpisodeNotFound { id: String },

    /// Invalid episode data.
    #[error("Invalid episode: {message}")]
    InvalidEpisode { message: String },

    /// Buffer full (backpressure).
    #[error("Event buffer full, backpressure applied")]
    BufferFull,

    /// Model not found.
    #[error("Model not found: {name}")]
    ModelNotFound { name: String },

    /// Model version not found.
    #[error("Model version not found: {name}@{version}")]
    VersionNotFound { name: String, version: String },

    /// Invalid model artifact.
    #[error("Invalid model artifact: {message}")]
    InvalidArtifact { message: String },

    /// Checksum mismatch.
    #[error("Checksum mismatch for {name}: expected {expected}, got {actual}")]
    ChecksumMismatch {
        name: String,
        expected: String,
        actual: String,
    },

    /// Shadow mode error.
    #[error("Shadow mode error: {message}")]
    ShadowModeError { message: String },

    /// Promotion error.
    #[error("Model promotion failed: {message}")]
    PromotionError { message: String },

    /// Serialization error.
    #[error("Serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    /// IO error.
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    /// Channel error.
    #[error("Channel error: {message}")]
    Channel { message: String },

    /// Configuration error.
    #[error("Configuration error: {message}")]
    Config { message: String },

    /// Internal error.
    #[error("Internal error: {message}")]
    Internal { message: String },
}

impl LearningError {
    /// Create a storage error.
    pub fn storage(message: impl Into<String>) -> Self {
        Self::Storage {
            message: message.into(),
        }
    }

    /// Create an invalid episode error.
    pub fn invalid_episode(message: impl Into<String>) -> Self {
        Self::InvalidEpisode {
            message: message.into(),
        }
    }

    /// Create an invalid artifact error.
    pub fn invalid_artifact(message: impl Into<String>) -> Self {
        Self::InvalidArtifact {
            message: message.into(),
        }
    }

    /// Create a channel error.
    pub fn channel(message: impl Into<String>) -> Self {
        Self::Channel {
            message: message.into(),
        }
    }

    /// Create a config error.
    pub fn config(message: impl Into<String>) -> Self {
        Self::Config {
            message: message.into(),
        }
    }

    /// Check if this error indicates backpressure.
    pub fn is_backpressure(&self) -> bool {
        matches!(self, LearningError::BufferFull)
    }

    /// Check if this is a retryable error.
    pub fn is_retryable(&self) -> bool {
        matches!(
            self,
            LearningError::BufferFull
                | LearningError::Storage { .. }
                | LearningError::Io(_)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_error_creation() {
        let err = LearningError::storage("disk full");
        assert!(err.to_string().contains("disk full"));
    }

    #[test]
    fn test_backpressure_detection() {
        assert!(LearningError::BufferFull.is_backpressure());
        assert!(!LearningError::storage("test").is_backpressure());
    }

    #[test]
    fn test_retryable_detection() {
        assert!(LearningError::BufferFull.is_retryable());
        assert!(LearningError::storage("test").is_retryable());
        assert!(!LearningError::invalid_episode("test").is_retryable());
    }
}
