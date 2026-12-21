//! Configuration schema definitions.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

/// Runtime configuration section.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeConfig {
    /// Human-readable name, used as ROS node name.
    pub name: String,

    /// ROS 2 domain ID (0-232).
    #[serde(default)]
    pub ros_domain_id: u8,

    /// Log level: trace, debug, info, warn, error.
    #[serde(default = "default_log_level")]
    pub log_level: String,

    /// Enable structured JSON logging for fleet backends.
    #[serde(default)]
    pub structured_logs: bool,

    /// Path to audit log output.
    #[serde(default)]
    pub audit_log_path: Option<PathBuf>,
}

fn default_log_level() -> String {
    "info".to_string()
}

/// Executor configuration section.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutorsConfig {
    /// Number of threads for the control executor (high priority).
    #[serde(default = "default_control_threads")]
    pub control_threads: usize,

    /// Number of threads for the perception executor (medium priority).
    #[serde(default = "default_perception_threads")]
    pub perception_threads: usize,

    /// Number of threads for the cognitive executor (normal priority).
    #[serde(default = "default_cognitive_threads")]
    pub cognitive_threads: usize,

    /// Number of threads for the learning executor (low priority).
    #[serde(default = "default_learning_threads")]
    pub learning_threads: usize,

    /// Enable deadline monitoring.
    #[serde(default = "default_true")]
    pub enable_deadlines: bool,

    /// Default deadline for control callbacks (microseconds).
    #[serde(default = "default_control_deadline")]
    pub control_deadline_us: u64,

    /// Default deadline for perception callbacks (microseconds).
    #[serde(default = "default_perception_deadline")]
    pub perception_deadline_us: u64,

    /// CPU core affinity configuration.
    #[serde(default)]
    pub affinity: Option<ExecutorAffinityConfig>,
}

fn default_control_threads() -> usize {
    2
}
fn default_perception_threads() -> usize {
    4
}
fn default_cognitive_threads() -> usize {
    2
}
fn default_learning_threads() -> usize {
    1
}
fn default_true() -> bool {
    true
}
fn default_control_deadline() -> u64 {
    1000
}
fn default_perception_deadline() -> u64 {
    10000
}

impl Default for ExecutorsConfig {
    fn default() -> Self {
        Self {
            control_threads: default_control_threads(),
            perception_threads: default_perception_threads(),
            cognitive_threads: default_cognitive_threads(),
            learning_threads: default_learning_threads(),
            enable_deadlines: default_true(),
            control_deadline_us: default_control_deadline(),
            perception_deadline_us: default_perception_deadline(),
            affinity: None,
        }
    }
}

/// CPU core affinity configuration.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ExecutorAffinityConfig {
    /// CPU cores for control executor.
    pub control_cores: Option<Vec<usize>>,
    /// CPU cores for perception executor.
    pub perception_cores: Option<Vec<usize>>,
    /// CPU cores for cognitive executor.
    pub cognitive_cores: Option<Vec<usize>>,
    /// CPU cores for learning executor.
    pub learning_cores: Option<Vec<usize>>,
    /// CPU cores for ROS bridge executor.
    pub ros_bridge_cores: Option<Vec<usize>>,
}

/// Components configuration section.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ComponentsConfig {
    /// List of component modules to load.
    #[serde(default)]
    pub load: Vec<String>,

    /// Component-specific configuration (flattened).
    #[serde(flatten)]
    pub component_configs: HashMap<String, toml::Value>,
}

/// Health monitoring configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthConfig {
    /// Enable component health monitoring.
    #[serde(default = "default_true")]
    pub enabled: bool,

    /// Watchdog timeout (milliseconds).
    #[serde(default = "default_watchdog_timeout")]
    pub watchdog_timeout_ms: u64,

    /// Maximum consecutive deadline misses before restart.
    #[serde(default = "default_max_deadline_misses")]
    pub max_deadline_misses: u32,

    /// Action on component failure.
    #[serde(default)]
    pub failure_action: FailureAction,

    /// Maximum restart attempts before escalation.
    #[serde(default = "default_max_restart_attempts")]
    pub max_restart_attempts: u32,

    /// Publish diagnostics to ROS.
    #[serde(default)]
    pub publish_diagnostics: bool,

    /// Diagnostics publish rate (Hz).
    #[serde(default = "default_diagnostics_rate")]
    pub diagnostics_rate_hz: f64,
}

fn default_watchdog_timeout() -> u64 {
    5000
}
fn default_max_deadline_misses() -> u32 {
    3
}
fn default_max_restart_attempts() -> u32 {
    3
}
fn default_diagnostics_rate() -> f64 {
    1.0
}

impl Default for HealthConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            watchdog_timeout_ms: default_watchdog_timeout(),
            max_deadline_misses: default_max_deadline_misses(),
            failure_action: FailureAction::default(),
            max_restart_attempts: default_max_restart_attempts(),
            publish_diagnostics: false,
            diagnostics_rate_hz: default_diagnostics_rate(),
        }
    }
}

/// Action to take on component failure.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum FailureAction {
    /// Restart the failed component.
    #[default]
    Restart,
    /// Enter safe state (stop motion, maintain position).
    SafeState,
    /// Shutdown the runtime.
    Shutdown,
}

/// ROS 2 bridge configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Ros2Config {
    /// Enable the ROS 2 bridge.
    #[serde(default = "default_true")]
    pub enabled: bool,

    /// ROS 2 namespace (e.g., "/robot").
    #[serde(default)]
    pub namespace: String,

    /// Enable lifecycle node interface.
    #[serde(default = "default_true")]
    pub lifecycle_enabled: bool,

    /// Enable parameter server.
    #[serde(default = "default_true")]
    pub parameters_enabled: bool,

    /// Enable TF2 broadcasting.
    #[serde(default = "default_true")]
    pub tf_enabled: bool,

    /// Default QoS preset for topics.
    #[serde(default)]
    pub default_qos: QosPreset,

    /// Topic bridging configuration.
    #[serde(default)]
    pub topic_bridges: Vec<TopicBridgeConfig>,

    /// Service configurations.
    #[serde(default)]
    pub services: Vec<ServiceBridgeConfig>,
}

impl Default for Ros2Config {
    fn default() -> Self {
        Self {
            enabled: true,
            namespace: String::new(),
            lifecycle_enabled: true,
            parameters_enabled: true,
            tf_enabled: true,
            default_qos: QosPreset::default(),
            topic_bridges: Vec::new(),
            services: Vec::new(),
        }
    }
}

/// QoS preset for ROS 2 topics.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum QosPreset {
    /// Default QoS (reliable, volatile, depth 10).
    #[default]
    Default,
    /// Sensor data QoS (best effort, volatile, depth 5).
    SensorData,
    /// Parameters QoS (reliable, transient local).
    Parameters,
    /// Services QoS (reliable, volatile).
    Services,
    /// System default.
    SystemDefault,
}

/// Configuration for bridging an internal topic to ROS 2.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TopicBridgeConfig {
    /// Internal topic name.
    pub internal_topic: String,
    /// ROS 2 topic name.
    pub ros_topic: String,
    /// ROS 2 message type (e.g., "sensor_msgs/msg/LaserScan").
    pub ros_type: String,
    /// Bridge direction.
    #[serde(default)]
    pub direction: BridgeDirection,
    /// Optional rate limit (Hz).
    pub rate_limit_hz: Option<f64>,
    /// QoS preset override.
    pub qos: Option<QosPreset>,
}

/// Direction for topic bridging.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum BridgeDirection {
    /// Internal to ROS 2 (publish).
    #[default]
    ToRos,
    /// ROS 2 to internal (subscribe).
    FromRos,
    /// Bidirectional bridging.
    Bidirectional,
}

/// Configuration for bridging an internal RPC to a ROS 2 service.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceBridgeConfig {
    /// Internal service/RPC name.
    pub internal_name: String,
    /// ROS 2 service name.
    pub ros_name: String,
    /// ROS 2 service type (e.g., "std_srvs/srv/Trigger").
    pub ros_type: String,
}

impl std::fmt::Display for FailureAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Restart => write!(f, "restart"),
            Self::SafeState => write!(f, "safe_state"),
            Self::Shutdown => write!(f, "shutdown"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_executors_default() {
        let config = ExecutorsConfig::default();
        assert_eq!(config.control_threads, 2);
        assert_eq!(config.perception_threads, 4);
        assert!(config.enable_deadlines);
    }

    #[test]
    fn test_health_default() {
        let config = HealthConfig::default();
        assert!(config.enabled);
        assert_eq!(config.failure_action, FailureAction::Restart);
    }

    #[test]
    fn test_failure_action_display() {
        assert_eq!(FailureAction::Restart.to_string(), "restart");
        assert_eq!(FailureAction::SafeState.to_string(), "safe_state");
        assert_eq!(FailureAction::Shutdown.to_string(), "shutdown");
    }
}
