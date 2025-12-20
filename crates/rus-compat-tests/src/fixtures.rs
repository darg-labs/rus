//! Test fixtures for compatibility testing.
//!
//! Provides utilities for setting up test environments that simulate
//! ROS 2 node interactions.

use rus_bus::TopicRegistry;
use rus_config::{HealthConfig, Manifest};
use rus_health::HealthMonitor;
use rus_ros2::{BridgeConfig, Ros2Bridge};
use std::sync::Arc;

/// Test fixture for ROS 2 bridge testing.
pub struct BridgeFixture {
    /// The ROS 2 bridge instance.
    pub bridge: Arc<Ros2Bridge>,
    /// Topic registry for internal topics.
    pub topic_registry: Arc<TopicRegistry>,
    /// Health monitor.
    pub health_monitor: Arc<HealthMonitor>,
}

impl BridgeFixture {
    /// Create a new bridge fixture with default configuration.
    pub fn new(node_name: &str) -> Self {
        let topic_registry = Arc::new(TopicRegistry::new());
        let health_monitor = Arc::new(HealthMonitor::new(&HealthConfig::default()));

        let config = BridgeConfig {
            node_name: node_name.to_string(),
            namespace: "/".to_string(),
            domain_id: 0,
            enable_lifecycle: true,
            enable_parameters: true,
            topic_bridges: Vec::new(),
        };

        let bridge = Ros2Bridge::new(config, topic_registry.clone(), health_monitor.clone())
            .expect("Failed to create bridge");

        Self {
            bridge: Arc::new(bridge),
            topic_registry,
            health_monitor,
        }
    }

    /// Create a fixture with custom configuration.
    pub fn with_config(config: BridgeConfig) -> Self {
        let topic_registry = Arc::new(TopicRegistry::new());
        let health_monitor = Arc::new(HealthMonitor::new(&HealthConfig::default()));

        let bridge = Ros2Bridge::new(config, topic_registry.clone(), health_monitor.clone())
            .expect("Failed to create bridge");

        Self {
            bridge: Arc::new(bridge),
            topic_registry,
            health_monitor,
        }
    }
}

/// Test fixture for runtime testing.
pub struct RuntimeFixture {
    /// The manifest configuration.
    pub manifest: Manifest,
}

impl RuntimeFixture {
    /// Create a minimal runtime fixture.
    pub fn minimal(name: &str) -> Self {
        Self {
            manifest: Manifest::minimal(name),
        }
    }
}

/// Helper to create unique test names.
pub fn unique_name(prefix: &str) -> String {
    format!("{}_{}", prefix, uuid::Uuid::new_v4().simple())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_bridge_fixture_creation() {
        let fixture = BridgeFixture::new("test_node");
        assert_eq!(fixture.bridge.config().node_name, "test_node");
    }

    #[test]
    fn test_unique_name() {
        let name1 = unique_name("test");
        let name2 = unique_name("test");
        assert_ne!(name1, name2);
        assert!(name1.starts_with("test_"));
    }
}
