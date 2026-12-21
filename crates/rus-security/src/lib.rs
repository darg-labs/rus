//! Security foundation for the RUS runtime.
//!
//! This crate provides:
//! - [`Sros2Config`] for loading SROS2 governance and permissions
//! - [`SecretStore`] for secure secret management with zeroization
//! - [`AuditLog`] for signed audit logging
//! - [`AuthorizationManager`] for skill authorization and dual authorization
//! - [`SecurityContext`] for per-request security context
//!
//! # Security Model
//!
//! The security model follows ROS 2 SROS2 patterns while adding:
//! - Zeroizing secrets in memory
//! - Audit logging with integrity verification
//! - Dual authorization for critical operations
//!
//! # Example
//!
//! ```ignore
//! use rus_security::{SecurityContext, AuthorizationManager, SafetyLevel};
//!
//! let auth_manager = AuthorizationManager::new();
//! let ctx = SecurityContext::new("robot_operator");
//!
//! // Check if user can execute a critical skill
//! if auth_manager.is_authorized(&ctx, "emergency_stop", SafetyLevel::Critical).await {
//!     // Execute the skill
//! }
//! ```

pub mod audit;
pub mod authorization;
pub mod context;
pub mod error;
pub mod keystore;
pub mod secrets;
pub mod sros2;

pub use audit::{AuditEntry, AuditEvent, AuditLog, AuditSeverity};
pub use authorization::{AuthorizationManager, AuthorizationPolicy, AuthorizationResult};
pub use context::{Identity, SecurityContext};
pub use error::{SecurityError, SecurityResult};
pub use keystore::{KeyStore, KeyType};
pub use secrets::{Secret, SecretStore};
pub use sros2::{Sros2Config, Sros2Permissions, Sros2Policy};
