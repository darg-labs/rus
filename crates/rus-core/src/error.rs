//! Error types with machine-readable error codes.

use std::time::Duration;
use thiserror::Error;

/// Error codes for machine-readable handling.
///
/// These codes are stable and can be used for programmatic error handling,
/// monitoring dashboards, and debugging.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum ErrorCode {
    // Component errors (1xxx)
    /// Component initialization failed
    ComponentInitFailed = 1001,
    /// Component activation failed
    ComponentActivationFailed = 1002,
    /// Error during component execution
    ComponentExecutionError = 1003,
    /// Component callback exceeded deadline
    ComponentDeadlineExceeded = 1004,
    /// Component was cancelled
    ComponentCancelled = 1005,
    /// Referenced component does not exist
    ComponentNotFound = 1006,

    // Topic/Channel errors (5xxx)
    /// Topic does not exist
    TopicNotFound = 5001,
    /// Type doesn't match topic schema
    TopicTypeMismatch = 5002,
    /// Failed to send message
    TopicSendFailed = 5003,
    /// Channel was closed
    TopicChannelClosed = 5004,
    /// Channel full, backpressure applied
    TopicBackpressure = 5005,
}

impl ErrorCode {
    /// Get the numeric code value.
    #[must_use]
    pub const fn as_u16(&self) -> u16 {
        *self as u16
    }

    /// Get a short name for this error code.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::ComponentInitFailed => "COMPONENT_INIT_FAILED",
            Self::ComponentActivationFailed => "COMPONENT_ACTIVATION_FAILED",
            Self::ComponentExecutionError => "COMPONENT_EXECUTION_ERROR",
            Self::ComponentDeadlineExceeded => "COMPONENT_DEADLINE_EXCEEDED",
            Self::ComponentCancelled => "COMPONENT_CANCELLED",
            Self::ComponentNotFound => "COMPONENT_NOT_FOUND",
            Self::TopicNotFound => "TOPIC_NOT_FOUND",
            Self::TopicTypeMismatch => "TOPIC_TYPE_MISMATCH",
            Self::TopicSendFailed => "TOPIC_SEND_FAILED",
            Self::TopicChannelClosed => "TOPIC_CHANNEL_CLOSED",
            Self::TopicBackpressure => "TOPIC_BACKPRESSURE",
        }
    }
}

impl std::fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.name(), self.as_u16())
    }
}

/// Errors that can occur during component lifecycle and execution.
#[derive(Debug, Error)]
pub enum ComponentError {
    /// Component initialization failed.
    #[error("initialization failed: {0}")]
    InitFailed(String),

    /// Component activation failed.
    #[error("activation failed: {0}")]
    ActivationFailed(String),

    /// Error during component execution.
    #[error("execution error: {0}")]
    ExecutionError(String),

    /// Topic-related error.
    #[error("topic error: {0}")]
    TopicError(#[from] TopicError),

    /// Component was cancelled.
    #[error("cancelled")]
    Cancelled,

    /// Component callback exceeded its deadline.
    #[error("deadline exceeded: took {actual:?}, limit {deadline:?}")]
    DeadlineExceeded {
        /// Actual execution time
        actual: Duration,
        /// Configured deadline
        deadline: Duration,
    },
}

impl ComponentError {
    /// Get the error code for this error.
    #[must_use]
    pub const fn code(&self) -> ErrorCode {
        match self {
            Self::InitFailed(_) => ErrorCode::ComponentInitFailed,
            Self::ActivationFailed(_) => ErrorCode::ComponentActivationFailed,
            Self::ExecutionError(_) => ErrorCode::ComponentExecutionError,
            Self::TopicError(_) => ErrorCode::TopicSendFailed,
            Self::Cancelled => ErrorCode::ComponentCancelled,
            Self::DeadlineExceeded { .. } => ErrorCode::ComponentDeadlineExceeded,
        }
    }

    /// Check if this error is recoverable (can retry).
    #[must_use]
    pub const fn is_recoverable(&self) -> bool {
        match self {
            Self::DeadlineExceeded { .. } => true,
            Self::TopicError(e) => e.is_recoverable(),
            Self::Cancelled => false,
            Self::InitFailed(_) | Self::ActivationFailed(_) | Self::ExecutionError(_) => false,
        }
    }
}

/// Errors related to topic operations.
#[derive(Debug, Error)]
pub enum TopicError {
    /// Topic does not exist.
    #[error("topic not found: {0}")]
    NotFound(String),

    /// Type mismatch when accessing a topic.
    #[error("type mismatch for topic {topic}: expected {expected}, got {actual}")]
    TypeMismatch {
        /// Topic name
        topic: String,
        /// Expected type name
        expected: String,
        /// Actual type name
        actual: String,
    },

    /// Failed to send message.
    #[error("send failed: {0}")]
    SendFailed(String),

    /// Channel was closed.
    #[error("channel closed")]
    ChannelClosed,

    /// Channel is full (backpressure).
    #[error("backpressure: channel full")]
    Backpressure,
}

impl TopicError {
    /// Get the error code for this error.
    #[must_use]
    pub const fn code(&self) -> ErrorCode {
        match self {
            Self::NotFound(_) => ErrorCode::TopicNotFound,
            Self::TypeMismatch { .. } => ErrorCode::TopicTypeMismatch,
            Self::SendFailed(_) => ErrorCode::TopicSendFailed,
            Self::ChannelClosed => ErrorCode::TopicChannelClosed,
            Self::Backpressure => ErrorCode::TopicBackpressure,
        }
    }

    /// Check if this error is recoverable.
    #[must_use]
    pub const fn is_recoverable(&self) -> bool {
        matches!(self, Self::Backpressure)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_error_codes() {
        assert_eq!(ErrorCode::ComponentInitFailed.as_u16(), 1001);
        assert_eq!(ErrorCode::TopicNotFound.as_u16(), 5001);
    }

    #[test]
    fn test_component_error_code() {
        let err = ComponentError::InitFailed("test".to_string());
        assert_eq!(err.code(), ErrorCode::ComponentInitFailed);

        let err = ComponentError::DeadlineExceeded {
            actual: Duration::from_millis(10),
            deadline: Duration::from_millis(5),
        };
        assert_eq!(err.code(), ErrorCode::ComponentDeadlineExceeded);
    }

    #[test]
    fn test_topic_error_from() {
        let topic_err = TopicError::NotFound("test".to_string());
        let comp_err: ComponentError = topic_err.into();
        assert!(matches!(comp_err, ComponentError::TopicError(_)));
    }

    #[test]
    fn test_recoverable() {
        assert!(ComponentError::DeadlineExceeded {
            actual: Duration::from_millis(10),
            deadline: Duration::from_millis(5),
        }
        .is_recoverable());

        assert!(!ComponentError::Cancelled.is_recoverable());
        assert!(TopicError::Backpressure.is_recoverable());
        assert!(!TopicError::ChannelClosed.is_recoverable());
    }
}
