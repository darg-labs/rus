//! Error types for ASP operations.

use thiserror::Error;

/// Result type for ASP operations.
pub type AspResult<T> = Result<T, AspError>;

/// Errors that can occur during ASP operations.
#[derive(Debug, Error)]
pub enum AspError {
    /// Domain file not found.
    #[error("Domain file not found: {path}")]
    DomainNotFound { path: String },

    /// Invalid domain syntax.
    #[error("Invalid domain syntax: {message}")]
    InvalidDomain { message: String },

    /// Encoding error.
    #[error("Failed to encode problem: {message}")]
    EncodingError { message: String },

    /// Clingo solver error.
    #[error("Clingo solver error: {message}")]
    SolverError { message: String },

    /// Solver not found.
    #[error("Clingo solver not found. Please install clingo: {hint}")]
    SolverNotFound { hint: String },

    /// Solver timeout.
    #[error("Solver timeout after {timeout_secs} seconds")]
    Timeout { timeout_secs: u64 },

    /// Problem is unsatisfiable.
    #[error("Problem is unsatisfiable: {reason}")]
    Unsatisfiable { reason: String },

    /// No answer sets found.
    #[error("No answer sets found")]
    NoAnswerSets,

    /// Parse error.
    #[error("Failed to parse solver output: {message}")]
    ParseError { message: String },

    /// Translation error.
    #[error("Failed to translate to plan: {message}")]
    TranslationError { message: String },

    /// Invalid problem specification.
    #[error("Invalid problem: {message}")]
    InvalidProblem { message: String },

    /// Missing required action.
    #[error("Action not found in domain: {action}")]
    ActionNotFound { action: String },

    /// IO error.
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    /// Serialization error.
    #[error("Serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    /// TOML parsing error.
    #[error("TOML parsing error: {0}")]
    TomlParse(#[from] toml::de::Error),

    /// Internal error.
    #[error("Internal error: {message}")]
    Internal { message: String },
}

impl AspError {
    /// Create a domain not found error.
    pub fn domain_not_found(path: impl Into<String>) -> Self {
        Self::DomainNotFound { path: path.into() }
    }

    /// Create an invalid domain error.
    pub fn invalid_domain(message: impl Into<String>) -> Self {
        Self::InvalidDomain {
            message: message.into(),
        }
    }

    /// Create an encoding error.
    pub fn encoding_error(message: impl Into<String>) -> Self {
        Self::EncodingError {
            message: message.into(),
        }
    }

    /// Create a solver error.
    pub fn solver_error(message: impl Into<String>) -> Self {
        Self::SolverError {
            message: message.into(),
        }
    }

    /// Create a parse error.
    pub fn parse_error(message: impl Into<String>) -> Self {
        Self::ParseError {
            message: message.into(),
        }
    }

    /// Create a translation error.
    pub fn translation_error(message: impl Into<String>) -> Self {
        Self::TranslationError {
            message: message.into(),
        }
    }

    /// Create an invalid problem error.
    pub fn invalid_problem(message: impl Into<String>) -> Self {
        Self::InvalidProblem {
            message: message.into(),
        }
    }

    /// Create an unsatisfiable error.
    pub fn unsatisfiable(reason: impl Into<String>) -> Self {
        Self::Unsatisfiable {
            reason: reason.into(),
        }
    }

    /// Check if this is a recoverable error.
    pub fn is_recoverable(&self) -> bool {
        matches!(
            self,
            AspError::Timeout { .. } | AspError::Unsatisfiable { .. } | AspError::NoAnswerSets
        )
    }

    /// Check if constraint relaxation might help.
    pub fn should_try_relaxation(&self) -> bool {
        matches!(
            self,
            AspError::Unsatisfiable { .. } | AspError::NoAnswerSets
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_error_creation() {
        let err = AspError::domain_not_found("/path/to/domain.lp");
        assert!(matches!(err, AspError::DomainNotFound { .. }));
        assert!(err.to_string().contains("/path/to/domain.lp"));
    }

    #[test]
    fn test_recoverable_errors() {
        assert!(AspError::Timeout { timeout_secs: 30 }.is_recoverable());
        assert!(AspError::unsatisfiable("test").is_recoverable());
        assert!(AspError::NoAnswerSets.is_recoverable());
        assert!(!AspError::solver_error("test").is_recoverable());
    }

    #[test]
    fn test_relaxation_hint() {
        assert!(AspError::unsatisfiable("test").should_try_relaxation());
        assert!(AspError::NoAnswerSets.should_try_relaxation());
        assert!(!AspError::Timeout { timeout_secs: 30 }.should_try_relaxation());
    }
}
