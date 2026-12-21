//! RUS Runtime library - ROS 2 compatible Rust robotics runtime.
//!
//! This crate provides the main runtime that ties together all RUS subsystems:
//! - Topic registry for internal message passing
//! - Executor pools for priority-based scheduling
//! - Component management with lifecycle support
//! - Health monitoring and failure handling

pub mod component_manager;
pub mod runtime;

pub use component_manager::ComponentManager;
pub use runtime::{Runtime, RuntimeState};

/// Prelude for convenient imports.
pub mod prelude {
    pub use crate::component_manager::ComponentManager;
    pub use crate::runtime::{Runtime, RuntimeState};
    pub use rus_bus::{Publisher, Subscriber, Topic, TopicConfig, TopicRegistry};
    pub use rus_config::Manifest;
    pub use rus_core::prelude::*;
    pub use rus_executor::ExecutorSet;
    pub use rus_health::{HealthMonitor, HealthStatus};
}
