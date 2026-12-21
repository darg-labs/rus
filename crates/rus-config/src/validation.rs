//! Configuration validation.

use crate::Manifest;
use anyhow::{bail, Result};

/// A validation error with field and message.
#[derive(Debug, Clone)]
pub struct ValidationError {
    /// The field that failed validation.
    pub field: String,
    /// The error message.
    pub message: String,
}

impl std::fmt::Display for ValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.field, self.message)
    }
}

/// Validate a configuration manifest.
///
/// # Errors
///
/// Returns an error if validation fails, with details about which fields
/// are invalid.
pub fn validate_config(manifest: &Manifest) -> Result<()> {
    let mut errors = Vec::new();

    // Validate runtime config
    if manifest.runtime.name.is_empty() {
        errors.push(ValidationError {
            field: "runtime.name".to_string(),
            message: "Name cannot be empty".to_string(),
        });
    }

    if manifest.runtime.name.contains(' ') {
        errors.push(ValidationError {
            field: "runtime.name".to_string(),
            message: "Name cannot contain spaces".to_string(),
        });
    }

    if manifest.runtime.ros_domain_id > 232 {
        errors.push(ValidationError {
            field: "runtime.ros_domain_id".to_string(),
            message: format!(
                "Domain ID {} is out of range (0-232)",
                manifest.runtime.ros_domain_id
            ),
        });
    }

    let valid_log_levels = ["trace", "debug", "info", "warn", "error"];
    if !valid_log_levels.contains(&manifest.runtime.log_level.to_lowercase().as_str()) {
        errors.push(ValidationError {
            field: "runtime.log_level".to_string(),
            message: format!(
                "Invalid log level '{}'. Valid levels: {:?}",
                manifest.runtime.log_level, valid_log_levels
            ),
        });
    }

    // Validate executor config
    if manifest.executors.control_threads == 0 {
        errors.push(ValidationError {
            field: "executors.control_threads".to_string(),
            message: "Thread count must be > 0".to_string(),
        });
    }

    if manifest.executors.perception_threads == 0 {
        errors.push(ValidationError {
            field: "executors.perception_threads".to_string(),
            message: "Thread count must be > 0".to_string(),
        });
    }

    if manifest.executors.cognitive_threads == 0 {
        errors.push(ValidationError {
            field: "executors.cognitive_threads".to_string(),
            message: "Thread count must be > 0".to_string(),
        });
    }

    // Learning threads can be 0 (disabled)

    if manifest.executors.control_deadline_us == 0 {
        errors.push(ValidationError {
            field: "executors.control_deadline_us".to_string(),
            message: "Deadline must be > 0".to_string(),
        });
    }

    if manifest.executors.perception_deadline_us == 0 {
        errors.push(ValidationError {
            field: "executors.perception_deadline_us".to_string(),
            message: "Deadline must be > 0".to_string(),
        });
    }

    // Validate health config
    if manifest.health.max_deadline_misses == 0 {
        errors.push(ValidationError {
            field: "health.max_deadline_misses".to_string(),
            message: "Max deadline misses must be > 0".to_string(),
        });
    }

    if manifest.health.max_restart_attempts == 0 {
        errors.push(ValidationError {
            field: "health.max_restart_attempts".to_string(),
            message: "Max restart attempts must be > 0".to_string(),
        });
    }

    if manifest.health.watchdog_timeout_ms == 0 {
        errors.push(ValidationError {
            field: "health.watchdog_timeout_ms".to_string(),
            message: "Watchdog timeout must be > 0".to_string(),
        });
    }

    if manifest.health.diagnostics_rate_hz <= 0.0 {
        errors.push(ValidationError {
            field: "health.diagnostics_rate_hz".to_string(),
            message: "Diagnostics rate must be > 0".to_string(),
        });
    }

    // Return errors if any
    if !errors.is_empty() {
        let error_messages: Vec<String> = errors.iter().map(|e| e.to_string()).collect();
        bail!(
            "Configuration validation failed:\n  {}",
            error_messages.join("\n  ")
        );
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_valid_config() {
        let manifest = Manifest::minimal("test_robot");
        assert!(validate_config(&manifest).is_ok());
    }

    #[test]
    fn test_empty_name() {
        let mut manifest = Manifest::minimal("");
        manifest.runtime.name = String::new();
        let result = validate_config(&manifest);
        assert!(result.is_err());
        assert!(result
            .unwrap_err()
            .to_string()
            .contains("Name cannot be empty"));
    }

    #[test]
    fn test_invalid_domain_id() {
        let mut manifest = Manifest::minimal("test");
        manifest.runtime.ros_domain_id = 250;
        let result = validate_config(&manifest);
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("out of range"));
    }

    #[test]
    fn test_invalid_log_level() {
        let mut manifest = Manifest::minimal("test");
        manifest.runtime.log_level = "invalid".to_string();
        let result = validate_config(&manifest);
        assert!(result.is_err());
        assert!(result
            .unwrap_err()
            .to_string()
            .contains("Invalid log level"));
    }

    #[test]
    fn test_zero_threads() {
        let mut manifest = Manifest::minimal("test");
        manifest.executors.control_threads = 0;
        let result = validate_config(&manifest);
        assert!(result.is_err());
        assert!(result
            .unwrap_err()
            .to_string()
            .contains("Thread count must be > 0"));
    }

    #[test]
    fn test_multiple_errors() {
        let mut manifest = Manifest::minimal("");
        manifest.runtime.name = String::new();
        manifest.runtime.ros_domain_id = 250;
        manifest.executors.control_threads = 0;

        let result = validate_config(&manifest);
        assert!(result.is_err());

        let error_msg = result.unwrap_err().to_string();
        assert!(error_msg.contains("Name cannot be empty"));
        assert!(error_msg.contains("out of range"));
        assert!(error_msg.contains("Thread count"));
    }
}
