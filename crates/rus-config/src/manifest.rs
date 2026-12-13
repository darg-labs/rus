//! Manifest loading and parsing.

use crate::schema::*;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// The complete runtime configuration manifest.
///
/// This struct represents the contents of `robot.toml`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    /// Runtime configuration.
    pub runtime: RuntimeConfig,

    /// Executor configuration.
    #[serde(default)]
    pub executors: ExecutorsConfig,

    /// Components configuration.
    #[serde(default)]
    pub components: ComponentsConfig,

    /// Health monitoring configuration.
    #[serde(default)]
    pub health: HealthConfig,

    /// ROS 2 bridge configuration.
    #[serde(default)]
    pub ros2: Ros2Config,
}

impl Manifest {
    /// Load manifest from a TOML file.
    ///
    /// # Errors
    ///
    /// Returns an error if the file cannot be read or parsed.
    pub fn from_file(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let contents = std::fs::read_to_string(path)
            .with_context(|| format!("Failed to read config file: {}", path.display()))?;

        Self::from_str(&contents)
    }

    /// Parse manifest from a TOML string.
    ///
    /// # Errors
    ///
    /// Returns an error if the TOML is invalid.
    #[allow(clippy::should_implement_trait)]
    pub fn from_str(contents: &str) -> Result<Self> {
        let manifest: Manifest =
            toml::from_str(contents).context("Failed to parse TOML configuration")?;

        Ok(manifest)
    }

    /// Search for config file in standard locations and load it.
    ///
    /// Search order:
    /// 1. Explicit path (if provided)
    /// 2. `./robot.toml`
    /// 3. `/etc/rus/robot.toml`
    ///
    /// # Errors
    ///
    /// Returns an error if no config file is found or parsing fails.
    pub fn find_and_load(explicit_path: Option<&Path>) -> Result<Self> {
        if let Some(path) = explicit_path {
            return Self::from_file(path);
        }

        // Search order
        let search_paths = [Path::new("./robot.toml"), Path::new("/etc/rus/robot.toml")];

        for path in &search_paths {
            if path.exists() {
                return Self::from_file(path);
            }
        }

        anyhow::bail!(
            "No robot.toml found. Searched: {:?}",
            search_paths
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
        );
    }

    /// Create a minimal manifest for testing.
    #[must_use]
    pub fn minimal(name: &str) -> Self {
        Self {
            runtime: RuntimeConfig {
                name: name.to_string(),
                ros_domain_id: 0,
                log_level: "info".to_string(),
                structured_logs: false,
                audit_log_path: None,
            },
            executors: ExecutorsConfig::default(),
            components: ComponentsConfig::default(),
            health: HealthConfig::default(),
            ros2: Ros2Config::default(),
        }
    }

    /// Serialize the manifest to a TOML string.
    ///
    /// # Errors
    ///
    /// Returns an error if serialization fails.
    pub fn to_toml(&self) -> Result<String> {
        toml::to_string_pretty(self).context("Failed to serialize manifest to TOML")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_minimal() {
        let toml = r#"
            [runtime]
            name = "test_robot"
        "#;

        let manifest = Manifest::from_str(toml).unwrap();
        assert_eq!(manifest.runtime.name, "test_robot");
        assert_eq!(manifest.runtime.ros_domain_id, 0);
        assert_eq!(manifest.runtime.log_level, "info");
    }

    #[test]
    fn test_parse_full() {
        let toml = r#"
            [runtime]
            name = "my_robot"
            ros_domain_id = 5
            log_level = "debug"
            structured_logs = true

            [executors]
            control_threads = 4
            perception_threads = 8
            enable_deadlines = true
            control_deadline_us = 500

            [health]
            enabled = true
            failure_action = "safe_state"
            max_deadline_misses = 5
        "#;

        let manifest = Manifest::from_str(toml).unwrap();
        assert_eq!(manifest.runtime.name, "my_robot");
        assert_eq!(manifest.runtime.ros_domain_id, 5);
        assert_eq!(manifest.executors.control_threads, 4);
        assert_eq!(manifest.executors.perception_threads, 8);
        assert_eq!(manifest.health.failure_action, FailureAction::SafeState);
        assert_eq!(manifest.health.max_deadline_misses, 5);
    }

    #[test]
    fn test_minimal_constructor() {
        let manifest = Manifest::minimal("test");
        assert_eq!(manifest.runtime.name, "test");
        assert_eq!(manifest.executors.control_threads, 2);
    }

    #[test]
    fn test_roundtrip() {
        let manifest = Manifest::minimal("test");
        let toml = manifest.to_toml().unwrap();
        let parsed = Manifest::from_str(&toml).unwrap();
        assert_eq!(manifest.runtime.name, parsed.runtime.name);
    }

    #[test]
    fn test_parse_error() {
        let toml = r#"
            [runtime]
            # missing name
        "#;

        let result = Manifest::from_str(toml);
        assert!(result.is_err());
    }
}
