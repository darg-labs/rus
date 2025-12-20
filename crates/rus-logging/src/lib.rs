//! Structured logging with secret redaction for the RUS runtime.
//!
//! This crate provides:
//! - Structured JSON logging for fleet backends
//! - Human-readable console logging for development
//! - Automatic redaction of secrets (API keys, passwords, tokens)
//!
//! # Example
//!
//! ```ignore
//! use rus_logging::{init_logging, LogConfig};
//!
//! let config = LogConfig {
//!     level: "info".to_string(),
//!     structured: false,
//!     audit_path: None,
//! };
//!
//! init_logging(&config).expect("Failed to initialize logging");
//! ```

pub mod format;
pub mod layer;
pub mod redact;

pub use layer::init_subscriber;
pub use redact::{redact_secrets, SecretPattern};

use anyhow::Result;
use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt, EnvFilter};

/// Logging configuration.
#[derive(Debug, Clone)]
pub struct LogConfig {
    /// Log level filter (trace, debug, info, warn, error).
    pub level: String,
    /// Enable structured JSON output.
    pub structured: bool,
    /// Path for audit logs (optional).
    pub audit_path: Option<String>,
}

impl Default for LogConfig {
    fn default() -> Self {
        Self {
            level: "info".to_string(),
            structured: false,
            audit_path: None,
        }
    }
}

/// Initialize the logging system.
///
/// This should be called once at the start of the runtime.
///
/// # Errors
///
/// Returns an error if the logging system fails to initialize.
pub fn init_logging(config: &LogConfig) -> Result<()> {
    let env_filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new(&config.level));

    if config.structured {
        // JSON output for fleet backends
        let subscriber = tracing_subscriber::registry()
            .with(env_filter)
            .with(tracing_subscriber::fmt::layer().json());
        subscriber.init();
    } else {
        // Human-readable output for development
        let subscriber = tracing_subscriber::registry()
            .with(env_filter)
            .with(
                tracing_subscriber::fmt::layer()
                    .with_target(true)
                    .with_thread_ids(false)
                    .with_file(false)
                    .with_line_number(false),
            );
        subscriber.init();
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_config() {
        let config = LogConfig::default();
        assert_eq!(config.level, "info");
        assert!(!config.structured);
        assert!(config.audit_path.is_none());
    }
}
