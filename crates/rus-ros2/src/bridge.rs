//! Main ROS 2 bridge connecting internal runtime to ROS 2.
//!
//! The bridge is the central coordinator for all ROS 2 integration:
//! - Manages the ROS 2 node
//! - Coordinates lifecycle state with internal components
//! - Routes topics between internal bus and ROS 2
//! - Exposes services and actions

use crate::lifecycle::{LifecycleCallbacks, LifecycleNode, LifecycleState};
use crate::node::{NodeHandle, NodeOptions};
use crate::topic_bridge::{TopicBridgeConfig, TopicBridgeManager};
use crate::{Ros2Error, Ros2Result};
use async_trait::async_trait;
use parking_lot::RwLock;
use rus_bus::TopicRegistry;
use rus_health::HealthMonitor;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;
use tracing::{debug, error, info, warn};

/// Configuration for the ROS 2 bridge.
#[derive(Debug, Clone)]
pub struct BridgeConfig {
    /// Node name for the ROS 2 node.
    pub node_name: String,
    /// Node namespace.
    pub namespace: String,
    /// ROS domain ID (0-232).
    pub domain_id: u8,
    /// Enable lifecycle node support.
    pub enable_lifecycle: bool,
    /// Enable parameter server.
    pub enable_parameters: bool,
    /// Topics to bridge.
    pub topic_bridges: Vec<TopicBridgeConfig>,
}

impl Default for BridgeConfig {
    fn default() -> Self {
        Self {
            node_name: "rus_robot".to_string(),
            namespace: "/".to_string(),
            domain_id: 0,
            enable_lifecycle: true,
            enable_parameters: true,
            topic_bridges: Vec::new(),
        }
    }
}

impl BridgeConfig {
    /// Create a new bridge config with a node name.
    pub fn new(node_name: impl Into<String>) -> Self {
        Self {
            node_name: node_name.into(),
            ..Default::default()
        }
    }

    /// Set the namespace.
    pub fn namespace(mut self, namespace: impl Into<String>) -> Self {
        self.namespace = namespace.into();
        self
    }

    /// Set the domain ID.
    pub fn domain_id(mut self, domain_id: u8) -> Self {
        self.domain_id = domain_id;
        self
    }

    /// Add a topic bridge.
    pub fn add_topic_bridge(mut self, config: TopicBridgeConfig) -> Self {
        self.topic_bridges.push(config);
        self
    }
}

/// Bridge state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeState {
    /// Not initialized.
    Uninitialized,
    /// Initialized but not running.
    Initialized,
    /// Running (spinning).
    Running,
    /// Shutting down.
    ShuttingDown,
    /// Stopped.
    Stopped,
}

/// The main ROS 2 bridge.
pub struct Ros2Bridge {
    config: BridgeConfig,
    state: RwLock<BridgeState>,
    node: Option<NodeHandle>,
    lifecycle: Arc<LifecycleNode>,
    topic_manager: TopicBridgeManager,
    topic_registry: Arc<TopicRegistry>,
    health_monitor: Arc<HealthMonitor>,
    cancel_token: CancellationToken,
}

impl Ros2Bridge {
    /// Create a new ROS 2 bridge.
    pub fn new(
        config: BridgeConfig,
        topic_registry: Arc<TopicRegistry>,
        health_monitor: Arc<HealthMonitor>,
    ) -> Ros2Result<Self> {
        info!(
            node = %config.node_name,
            namespace = %config.namespace,
            domain_id = config.domain_id,
            "Creating ROS 2 bridge"
        );

        // Create lifecycle node
        let lifecycle = Arc::new(LifecycleNode::new(&config.node_name));

        // Create topic bridge manager
        let topic_manager = TopicBridgeManager::new();

        // Add configured bridges
        for bridge_config in &config.topic_bridges {
            topic_manager.add_bridge(bridge_config.clone())?;
        }

        // Create ROS 2 node (in stub mode, this is a no-op)
        let node_options = NodeOptions::new(&config.node_name)
            .namespace(&config.namespace)
            .domain_id(config.domain_id);

        let node = NodeHandle::new(node_options).ok();

        Ok(Self {
            config,
            state: RwLock::new(BridgeState::Initialized),
            node,
            lifecycle,
            topic_manager,
            topic_registry,
            health_monitor,
            cancel_token: CancellationToken::new(),
        })
    }

    /// Get the bridge configuration.
    pub fn config(&self) -> &BridgeConfig {
        &self.config
    }

    /// Get the current bridge state.
    pub fn state(&self) -> BridgeState {
        *self.state.read()
    }

    /// Get the lifecycle node.
    pub fn lifecycle(&self) -> &Arc<LifecycleNode> {
        &self.lifecycle
    }

    /// Get the topic bridge manager.
    pub fn topic_manager(&self) -> &TopicBridgeManager {
        &self.topic_manager
    }

    /// Get the cancellation token.
    pub fn cancel_token(&self) -> &CancellationToken {
        &self.cancel_token
    }

    /// Add a topic bridge at runtime.
    pub fn add_topic_bridge(&self, config: TopicBridgeConfig) -> Ros2Result<()> {
        self.topic_manager.add_bridge(config)
    }

    /// Configure the lifecycle node.
    pub async fn configure(&self) -> Ros2Result<()> {
        info!("Configuring ROS 2 bridge");
        self.lifecycle.configure().await?;
        Ok(())
    }

    /// Activate the lifecycle node.
    pub async fn activate(&self) -> Ros2Result<()> {
        info!("Activating ROS 2 bridge");
        self.lifecycle.activate().await?;
        Ok(())
    }

    /// Deactivate the lifecycle node.
    pub async fn deactivate(&self) -> Ros2Result<()> {
        info!("Deactivating ROS 2 bridge");
        self.lifecycle.deactivate().await?;
        Ok(())
    }

    /// Start the bridge (begin spinning).
    ///
    /// Spins until the provided cancellation token is triggered or an error occurs.
    /// If no external token is provided, uses the internal cancel token.
    pub async fn spin(&self, external_cancel: CancellationToken) -> Ros2Result<()> {
        info!("Starting ROS 2 bridge spin loop");
        *self.state.write() = BridgeState::Running;

        // Main spin loop
        loop {
            tokio::select! {
                _ = self.cancel_token.cancelled() => {
                    info!("ROS 2 bridge internal cancellation requested");
                    break;
                }
                _ = external_cancel.cancelled() => {
                    info!("ROS 2 bridge external cancellation requested");
                    break;
                }
                _ = tokio::time::sleep(tokio::time::Duration::from_millis(10)) => {
                    // Spin once
                    if let Some(ref node) = self.node {
                        if let Err(e) = node.spin_once() {
                            warn!(error = %e, "Error during ROS 2 spin");
                        }
                    }

                    // Process topic bridges
                    self.process_bridges().await;
                }
            }
        }

        *self.state.write() = BridgeState::Stopped;
        Ok(())
    }

    /// Process topic bridges (forward messages).
    async fn process_bridges(&self) {
        // In a full implementation, this would:
        // 1. Check internal topics for new messages
        // 2. Forward to ROS publishers (respecting rate limits)
        // 3. Check ROS subscriptions for new messages
        // 4. Forward to internal topics

        // For now, this is a placeholder
        #[cfg(feature = "stub")]
        {
            // Stub mode: nothing to process
        }
    }

    /// Shutdown the bridge.
    pub async fn shutdown(&self) -> Ros2Result<()> {
        info!("Shutting down ROS 2 bridge");
        *self.state.write() = BridgeState::ShuttingDown;

        self.cancel_token.cancel();

        // Shutdown lifecycle
        self.lifecycle.shutdown().await?;

        *self.state.write() = BridgeState::Stopped;
        info!("ROS 2 bridge shutdown complete");
        Ok(())
    }

    /// Get bridge statistics.
    pub fn stats(&self) -> BridgeStats {
        BridgeStats {
            state: self.state(),
            lifecycle_state: self.lifecycle.state(),
            topic_bridges: self.topic_manager.len(),
            bridge_stats: self.topic_manager.aggregate_stats(),
        }
    }
}

impl std::fmt::Debug for Ros2Bridge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ros2Bridge")
            .field("node_name", &self.config.node_name)
            .field("state", &self.state())
            .field("lifecycle_state", &self.lifecycle.state())
            .field("topic_bridges", &self.topic_manager.len())
            .finish()
    }
}

/// Bridge statistics.
#[derive(Debug, Clone)]
pub struct BridgeStats {
    /// Current bridge state.
    pub state: BridgeState,
    /// Current lifecycle state.
    pub lifecycle_state: LifecycleState,
    /// Number of topic bridges.
    pub topic_bridges: usize,
    /// Aggregate bridge statistics.
    pub bridge_stats: crate::topic_bridge::BridgeStats,
}

#[cfg(test)]
mod tests {
    use super::*;
    use rus_config::HealthConfig;

    fn create_test_bridge() -> Ros2Bridge {
        let topic_registry = Arc::new(TopicRegistry::new());
        let health_monitor = Arc::new(HealthMonitor::new(&HealthConfig::default()));
        let config = BridgeConfig::new("test_robot");

        Ros2Bridge::new(config, topic_registry, health_monitor).unwrap()
    }

    #[test]
    fn test_bridge_creation() {
        let bridge = create_test_bridge();
        assert_eq!(bridge.config().node_name, "test_robot");
        assert_eq!(bridge.state(), BridgeState::Initialized);
    }

    #[tokio::test]
    async fn test_bridge_lifecycle() {
        let bridge = create_test_bridge();

        // Configure
        bridge.configure().await.unwrap();
        assert_eq!(bridge.lifecycle().state(), LifecycleState::Inactive);

        // Activate
        bridge.activate().await.unwrap();
        assert_eq!(bridge.lifecycle().state(), LifecycleState::Active);

        // Deactivate
        bridge.deactivate().await.unwrap();
        assert_eq!(bridge.lifecycle().state(), LifecycleState::Inactive);
    }

    #[test]
    fn test_add_topic_bridge() {
        let bridge = create_test_bridge();

        bridge
            .add_topic_bridge(TopicBridgeConfig::internal_to_ros(
                "/cmd_vel",
                "/robot/cmd_vel",
                "geometry_msgs/msg/Twist",
            ))
            .unwrap();

        assert_eq!(bridge.topic_manager().len(), 1);
    }

    #[test]
    fn test_bridge_config_builder() {
        let config = BridgeConfig::new("my_robot")
            .namespace("/robots")
            .domain_id(5)
            .add_topic_bridge(TopicBridgeConfig::internal_to_ros(
                "/a",
                "/b",
                "std_msgs/msg/String",
            ));

        assert_eq!(config.node_name, "my_robot");
        assert_eq!(config.namespace, "/robots");
        assert_eq!(config.domain_id, 5);
        assert_eq!(config.topic_bridges.len(), 1);
    }
}
