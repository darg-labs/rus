//! Topic bridging between internal bus and ROS 2.
//!
//! This module handles bidirectional bridging of topics:
//! - Internal → ROS: Publishing internal topics to ROS 2
//! - ROS → Internal: Subscribing to ROS 2 topics and forwarding internally

use crate::qos::QosProfile;
use crate::{Ros2Error, Ros2Result};
use dashmap::DashMap;
use parking_lot::RwLock;
use std::sync::Arc;
use std::time::Duration;
use tracing::{debug, info, warn};

/// Direction of topic bridging.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeDirection {
    /// Internal topic published to ROS.
    InternalToRos,
    /// ROS topic forwarded internally.
    RosToInternal,
    /// Bidirectional bridging.
    Bidirectional,
}

/// Configuration for a single topic bridge.
#[derive(Debug, Clone)]
pub struct TopicBridgeConfig {
    /// Internal topic name.
    pub internal_topic: String,
    /// ROS topic name (may differ from internal).
    pub ros_topic: String,
    /// ROS message type (e.g., "std_msgs/msg/String").
    pub ros_type: String,
    /// Bridge direction.
    pub direction: BridgeDirection,
    /// QoS profile for ROS side.
    pub qos: QosProfile,
    /// Rate limit (messages per second, 0 = unlimited).
    pub rate_limit_hz: f64,
    /// Whether to enable this bridge.
    pub enabled: bool,
}

impl TopicBridgeConfig {
    /// Create a new bridge config for internal-to-ROS bridging.
    pub fn internal_to_ros(
        internal_topic: impl Into<String>,
        ros_topic: impl Into<String>,
        ros_type: impl Into<String>,
    ) -> Self {
        Self {
            internal_topic: internal_topic.into(),
            ros_topic: ros_topic.into(),
            ros_type: ros_type.into(),
            direction: BridgeDirection::InternalToRos,
            qos: QosProfile::default(),
            rate_limit_hz: 0.0,
            enabled: true,
        }
    }

    /// Create a new bridge config for ROS-to-internal bridging.
    pub fn ros_to_internal(
        ros_topic: impl Into<String>,
        internal_topic: impl Into<String>,
        ros_type: impl Into<String>,
    ) -> Self {
        Self {
            internal_topic: internal_topic.into(),
            ros_topic: ros_topic.into(),
            ros_type: ros_type.into(),
            direction: BridgeDirection::RosToInternal,
            qos: QosProfile::default(),
            rate_limit_hz: 0.0,
            enabled: true,
        }
    }

    /// Set the QoS profile.
    pub fn with_qos(mut self, qos: QosProfile) -> Self {
        self.qos = qos;
        self
    }

    /// Set the rate limit.
    pub fn with_rate_limit(mut self, hz: f64) -> Self {
        self.rate_limit_hz = hz;
        self
    }

    /// Enable or disable the bridge.
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

/// Statistics for a topic bridge.
#[derive(Debug, Clone, Default)]
pub struct BridgeStats {
    /// Messages bridged.
    pub messages_bridged: u64,
    /// Messages dropped (rate limiting).
    pub messages_dropped: u64,
    /// Serialization errors.
    pub serialization_errors: u64,
    /// Last message timestamp.
    pub last_message_time: Option<std::time::Instant>,
}

/// A single topic bridge instance.
pub struct TopicBridge {
    config: TopicBridgeConfig,
    stats: RwLock<BridgeStats>,
    last_publish: RwLock<Option<std::time::Instant>>,
}

impl TopicBridge {
    /// Create a new topic bridge.
    pub fn new(config: TopicBridgeConfig) -> Self {
        Self {
            config,
            stats: RwLock::new(BridgeStats::default()),
            last_publish: RwLock::new(None),
        }
    }

    /// Get the bridge configuration.
    pub fn config(&self) -> &TopicBridgeConfig {
        &self.config
    }

    /// Get bridge statistics.
    pub fn stats(&self) -> BridgeStats {
        self.stats.read().clone()
    }

    /// Check if we should rate limit this message.
    pub fn should_rate_limit(&self) -> bool {
        if self.config.rate_limit_hz <= 0.0 {
            return false;
        }

        let min_interval = Duration::from_secs_f64(1.0 / self.config.rate_limit_hz);
        let last = self.last_publish.read();

        if let Some(last_time) = *last {
            last_time.elapsed() < min_interval
        } else {
            false
        }
    }

    /// Record a message being bridged.
    pub fn record_bridged(&self) {
        let mut stats = self.stats.write();
        stats.messages_bridged += 1;
        stats.last_message_time = Some(std::time::Instant::now());

        *self.last_publish.write() = Some(std::time::Instant::now());
    }

    /// Record a message being dropped.
    pub fn record_dropped(&self) {
        self.stats.write().messages_dropped += 1;
    }

    /// Record a serialization error.
    pub fn record_error(&self) {
        self.stats.write().serialization_errors += 1;
    }
}

impl std::fmt::Debug for TopicBridge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TopicBridge")
            .field("internal_topic", &self.config.internal_topic)
            .field("ros_topic", &self.config.ros_topic)
            .field("direction", &self.config.direction)
            .field("stats", &self.stats())
            .finish()
    }
}

/// Manager for all topic bridges.
pub struct TopicBridgeManager {
    bridges: DashMap<String, Arc<TopicBridge>>,
}

impl TopicBridgeManager {
    /// Create a new bridge manager.
    pub fn new() -> Self {
        Self {
            bridges: DashMap::new(),
        }
    }

    /// Add a topic bridge.
    pub fn add_bridge(&self, config: TopicBridgeConfig) -> Ros2Result<()> {
        let key = format!(
            "{}:{}:{:?}",
            config.internal_topic, config.ros_topic, config.direction
        );

        if self.bridges.contains_key(&key) {
            return Err(Ros2Error::TopicCreationFailed(format!(
                "Bridge already exists: {}",
                key
            )));
        }

        info!(
            internal = %config.internal_topic,
            ros = %config.ros_topic,
            direction = ?config.direction,
            "Adding topic bridge"
        );

        let bridge = Arc::new(TopicBridge::new(config));
        self.bridges.insert(key, bridge);
        Ok(())
    }

    /// Remove a topic bridge.
    pub fn remove_bridge(&self, internal_topic: &str, ros_topic: &str) {
        // Remove any direction
        for dir in [
            BridgeDirection::InternalToRos,
            BridgeDirection::RosToInternal,
            BridgeDirection::Bidirectional,
        ] {
            let key = format!("{}:{}:{:?}", internal_topic, ros_topic, dir);
            self.bridges.remove(&key);
        }
    }

    /// Get all bridges.
    pub fn list_bridges(&self) -> Vec<Arc<TopicBridge>> {
        self.bridges.iter().map(|r| r.value().clone()).collect()
    }

    /// Get aggregate statistics.
    pub fn aggregate_stats(&self) -> BridgeStats {
        let mut total = BridgeStats::default();
        for bridge in self.bridges.iter() {
            let stats = bridge.stats();
            total.messages_bridged += stats.messages_bridged;
            total.messages_dropped += stats.messages_dropped;
            total.serialization_errors += stats.serialization_errors;
        }
        total
    }

    /// Get number of bridges.
    pub fn len(&self) -> usize {
        self.bridges.len()
    }

    /// Check if empty.
    pub fn is_empty(&self) -> bool {
        self.bridges.is_empty()
    }
}

impl Default for TopicBridgeManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_bridge_config() {
        let config = TopicBridgeConfig::internal_to_ros(
            "/internal/cmd_vel",
            "/cmd_vel",
            "geometry_msgs/msg/Twist",
        )
        .with_rate_limit(10.0);

        assert_eq!(config.internal_topic, "/internal/cmd_vel");
        assert_eq!(config.ros_topic, "/cmd_vel");
        assert_eq!(config.rate_limit_hz, 10.0);
        assert_eq!(config.direction, BridgeDirection::InternalToRos);
    }

    #[test]
    fn test_rate_limiting() {
        let config = TopicBridgeConfig::internal_to_ros("/a", "/b", "std_msgs/msg/String")
            .with_rate_limit(1.0); // 1 Hz

        let bridge = TopicBridge::new(config);

        // First message should not be rate limited
        assert!(!bridge.should_rate_limit());

        // Record a message
        bridge.record_bridged();

        // Immediately after, should be rate limited
        assert!(bridge.should_rate_limit());
    }

    #[test]
    fn test_bridge_manager() {
        let manager = TopicBridgeManager::new();

        manager
            .add_bridge(TopicBridgeConfig::internal_to_ros(
                "/a",
                "/b",
                "std_msgs/msg/String",
            ))
            .unwrap();

        assert_eq!(manager.len(), 1);

        // Can't add duplicate
        let result = manager.add_bridge(TopicBridgeConfig::internal_to_ros(
            "/a",
            "/b",
            "std_msgs/msg/String",
        ));
        assert!(result.is_err());
    }
}
