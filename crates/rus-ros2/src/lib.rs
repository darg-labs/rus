//! ROS 2 compatibility layer for the RUS runtime.
//!
//! This crate provides the bridge between the internal RUS runtime and the ROS 2
//! ecosystem. It allows the runtime to appear as a standard ROS 2 node while
//! internally using the optimized RUS infrastructure.
//!
//! # Features
//!
//! - **Lifecycle Node**: Managed node with full lifecycle state machine
//! - **Topic Bridging**: Internal topics exposed to ROS with rate limiting
//! - **Service Mapping**: Internal RPC exposed as ROS services
//! - **Action Server**: Skills exposed as ROS actions
//! - **Parameter Server**: Parameters mirrored to ROS
//! - **TF2 Integration**: Transform broadcasting and lookup
//!
//! # Architecture
//!
//! ```text
//! ┌─────────────────────────────────────────────────────────┐
//! │                    RUS Runtime                          │
//! │  ┌─────────────┐  ┌─────────────┐  ┌─────────────┐     │
//! │  │ Components  │  │   Topics    │  │   Skills    │     │
//! │  └──────┬──────┘  └──────┬──────┘  └──────┬──────┘     │
//! │         │                │                │            │
//! │  ┌──────┴────────────────┴────────────────┴──────┐     │
//! │  │              ROS 2 Bridge (rus-ros2)          │     │
//! │  │  ┌──────────┐ ┌──────────┐ ┌──────────┐       │     │
//! │  │  │Lifecycle │ │  Topic   │ │  Action  │       │     │
//! │  │  │  Node    │ │  Bridge  │ │  Server  │       │     │
//! │  │  └──────────┘ └──────────┘ └──────────┘       │     │
//! │  └───────────────────────┬───────────────────────┘     │
//! └──────────────────────────┼─────────────────────────────┘
//!                            │
//!                    ┌───────┴───────┐
//!                    │   ROS 2 / DDS │
//!                    └───────────────┘
//! ```
//!
//! # Backends
//!
//! The crate supports multiple backends via feature flags:
//!
//! - `stub` (default): Mock implementation for development without ROS 2
//! - `rclrs`: Full ROS 2 integration via ros2-rust bindings
//!
//! # Example
//!
//! ```ignore
//! use rus_ros2::{Ros2Bridge, BridgeConfig};
//!
//! let config = BridgeConfig {
//!     node_name: "my_robot".to_string(),
//!     namespace: "/".to_string(),
//!     domain_id: 0,
//! };
//!
//! let bridge = Ros2Bridge::new(config, topic_registry, health_monitor)?;
//! bridge.spin().await?;
//! ```

pub mod action;
pub mod bridge;
pub mod lifecycle;
pub mod node;
pub mod parameter;
pub mod qos;
pub mod service;
pub mod tf2;
pub mod topic_bridge;
pub mod types;

#[cfg(feature = "stub")]
pub mod stub;

pub use action::{ActionConfig, ActionServer, GoalHandle, GoalPolicy};
pub use bridge::{BridgeConfig, Ros2Bridge};
pub use lifecycle::{LifecycleNode, LifecycleState, LifecycleTransition};
pub use node::{NodeHandle, NodeOptions};
pub use parameter::{ParameterDescriptor, ParameterServer, ParameterValue};
pub use qos::{QosProfile, QosPreset};
pub use service::{Service, ServiceConfig, ServiceHandler, ServiceManager};
pub use tf2::{
    Quaternion, StaticTransformBroadcaster, Transform, TransformBroadcaster, TransformBuffer,
    TransformListener, TransformStamped, Vector3,
};
pub use topic_bridge::{TopicBridge, TopicBridgeConfig};
pub use types::*;

/// Error types for ROS 2 operations.
#[derive(Debug, thiserror::Error)]
pub enum Ros2Error {
    /// Node initialization failed.
    #[error("node initialization failed: {0}")]
    NodeInitFailed(String),

    /// Topic creation failed.
    #[error("topic creation failed: {0}")]
    TopicCreationFailed(String),

    /// Service creation failed.
    #[error("service creation failed: {0}")]
    ServiceCreationFailed(String),

    /// Action server creation failed.
    #[error("action server creation failed: {0}")]
    ActionCreationFailed(String),

    /// Lifecycle transition failed.
    #[error("lifecycle transition failed: {transition} - {reason}")]
    LifecycleTransitionFailed {
        transition: String,
        reason: String,
    },

    /// Parameter error.
    #[error("parameter error: {0}")]
    ParameterError(String),

    /// Serialization error.
    #[error("serialization error: {0}")]
    SerializationError(String),

    /// Bridge not initialized.
    #[error("ROS 2 bridge not initialized")]
    NotInitialized,

    /// ROS 2 not available (stub mode).
    #[error("ROS 2 not available (running in stub mode)")]
    Ros2NotAvailable,
}

/// Result type for ROS 2 operations.
pub type Ros2Result<T> = Result<T, Ros2Error>;
