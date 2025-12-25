//! Security error types.

use thiserror::Error;

/// Result type for security operations.
pub type SecurityResult<T> = Result<T, SecurityError>;

/// Errors that can occur in security operations.
#[derive(Debug, Error)]
pub enum SecurityError {
    /// Authentication failed.
    #[error("Authentication failed: {0}")]
    AuthenticationFailed(String),

    /// Authorization denied.
    #[error("Authorization denied: {0}")]
    AuthorizationDenied(String),

    /// Dual authorization required.
    #[error("Dual authorization required for {operation}")]
    DualAuthorizationRequired { operation: String },

    /// Dual authorization pending.
    #[error("Dual authorization pending approval from {approver}")]
    DualAuthorizationPending { approver: String },

    /// Dual authorization expired.
    #[error("Dual authorization request expired")]
    DualAuthorizationExpired,

    /// Invalid token.
    #[error("Invalid token: {0}")]
    InvalidToken(String),

    /// Token expired.
    #[error("Token expired")]
    TokenExpired,

    /// Secret not found.
    #[error("Secret not found: {0}")]
    SecretNotFound(String),

    /// Key not found.
    #[error("Key not found: {0}")]
    KeyNotFound(String),

    /// Invalid key.
    #[error("Invalid key: {0}")]
    InvalidKey(String),

    /// Encryption failed.
    #[error("Encryption failed: {0}")]
    EncryptionFailed(String),

    /// Decryption failed.
    #[error("Decryption failed: {0}")]
    DecryptionFailed(String),

    /// Signature verification failed.
    #[error("Signature verification failed")]
    SignatureVerificationFailed,

    /// Certificate error.
    #[error("Certificate error: {0}")]
    CertificateError(String),

    /// SROS2 configuration error.
    #[error("SROS2 configuration error: {0}")]
    Sros2ConfigError(String),

    /// Governance policy violation.
    #[error("Governance policy violation: {0}")]
    GovernanceViolation(String),

    /// Audit log error.
    #[error("Audit log error: {0}")]
    AuditError(String),

    /// Audit integrity check failed.
    #[error("Audit log integrity check failed")]
    AuditIntegrityFailed,

    /// IO error.
    #[error("IO error: {0}")]
    IoError(#[from] std::io::Error),

    /// Configuration parse error.
    #[error("Configuration parse error: {0}")]
    ParseError(String),

    /// Internal error.
    #[error("Internal security error: {0}")]
    Internal(String),
}

impl SecurityError {
    /// Check if this error should be logged as a security event.
    pub fn is_security_event(&self) -> bool {
        matches!(
            self,
            SecurityError::AuthenticationFailed(_)
                | SecurityError::AuthorizationDenied(_)
                | SecurityError::InvalidToken(_)
                | SecurityError::SignatureVerificationFailed
                | SecurityError::GovernanceViolation(_)
                | SecurityError::AuditIntegrityFailed
        )
    }

    /// Get the severity level for audit logging.
    pub fn severity(&self) -> &'static str {
        match self {
            SecurityError::AuthenticationFailed(_) => "high",
            SecurityError::AuthorizationDenied(_) => "medium",
            SecurityError::GovernanceViolation(_) => "high",
            SecurityError::SignatureVerificationFailed => "critical",
            SecurityError::AuditIntegrityFailed => "critical",
            _ => "low",
        }
    }
}
