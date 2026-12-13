//! ROS 2 Lifecycle Node implementation.
//!
//! This module implements the managed lifecycle node pattern from ROS 2,
//! allowing external tools (ros2 lifecycle, nav2, etc.) to control
//! component state transitions.
//!
//! # Lifecycle States
//!
//! ```text
//!                    ┌─────────────┐
//!                    │ Unconfigured│
//!                    └──────┬──────┘
//!                           │ configure
//!                    ┌──────▼──────┐
//!              ┌─────│   Inactive  │◄────┐
//!              │     └──────┬──────┘     │
//!              │            │ activate   │ deactivate
//!              │     ┌──────▼──────┐     │
//!              │     │    Active   │─────┘
//!              │     └──────┬──────┘
//!      cleanup │            │ shutdown
//!              │     ┌──────▼──────┐
//!              └────►│  Finalized  │
//!                    └─────────────┘
//! ```

use crate::{Ros2Error, Ros2Result};
use async_trait::async_trait;
use parking_lot::RwLock;
use rus_core::ComponentState;
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

/// ROS 2 lifecycle state (matches lifecycle_msgs/msg/State).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
#[derive(Default)]
pub enum LifecycleState {
    /// Initial state after creation.
    #[default]
    Unknown = 0,
    /// Node is unconfigured.
    Unconfigured = 1,
    /// Node is inactive (configured but not processing).
    Inactive = 2,
    /// Node is active and processing.
    Active = 3,
    /// Node has been finalized.
    Finalized = 4,
    /// Transitioning (transient state).
    Configuring = 10,
    /// Transitioning (transient state).
    CleaningUp = 11,
    /// Transitioning (transient state).
    ShuttingDown = 12,
    /// Transitioning (transient state).
    Activating = 13,
    /// Transitioning (transient state).
    Deactivating = 14,
    /// Error during transition.
    ErrorProcessing = 15,
}

impl std::fmt::Display for LifecycleState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unknown => write!(f, "unknown"),
            Self::Unconfigured => write!(f, "unconfigured"),
            Self::Inactive => write!(f, "inactive"),
            Self::Active => write!(f, "active"),
            Self::Finalized => write!(f, "finalized"),
            Self::Configuring => write!(f, "configuring"),
            Self::CleaningUp => write!(f, "cleaningup"),
            Self::ShuttingDown => write!(f, "shuttingdown"),
            Self::Activating => write!(f, "activating"),
            Self::Deactivating => write!(f, "deactivating"),
            Self::ErrorProcessing => write!(f, "errorprocessing"),
        }
    }
}

impl From<ComponentState> for LifecycleState {
    fn from(state: ComponentState) -> Self {
        match state {
            ComponentState::Unconfigured => Self::Unconfigured,
            ComponentState::Inactive => Self::Inactive,
            ComponentState::Active => Self::Active,
            ComponentState::Finalized => Self::Finalized,
        }
    }
}

impl From<LifecycleState> for ComponentState {
    fn from(state: LifecycleState) -> Self {
        match state {
            LifecycleState::Unconfigured | LifecycleState::Unknown => Self::Unconfigured,
            LifecycleState::Inactive | LifecycleState::Configuring | LifecycleState::CleaningUp => {
                Self::Inactive
            }
            LifecycleState::Active | LifecycleState::Activating | LifecycleState::Deactivating => {
                Self::Active
            }
            LifecycleState::Finalized | LifecycleState::ShuttingDown => Self::Finalized,
            LifecycleState::ErrorProcessing => Self::Inactive,
        }
    }
}

/// ROS 2 lifecycle transition (matches lifecycle_msgs/msg/Transition).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum LifecycleTransition {
    /// Create node.
    Create = 0,
    /// Configure node (unconfigured → inactive).
    Configure = 1,
    /// Cleanup node (inactive → unconfigured).
    Cleanup = 2,
    /// Activate node (inactive → active).
    Activate = 3,
    /// Deactivate node (active → inactive).
    Deactivate = 4,
    /// Shutdown from unconfigured.
    UnconfiguredShutdown = 5,
    /// Shutdown from inactive.
    InactiveShutdown = 6,
    /// Shutdown from active.
    ActiveShutdown = 7,
    /// Destroy node.
    Destroy = 8,
}

impl std::fmt::Display for LifecycleTransition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Create => write!(f, "create"),
            Self::Configure => write!(f, "configure"),
            Self::Cleanup => write!(f, "cleanup"),
            Self::Activate => write!(f, "activate"),
            Self::Deactivate => write!(f, "deactivate"),
            Self::UnconfiguredShutdown => write!(f, "unconfigured_shutdown"),
            Self::InactiveShutdown => write!(f, "inactive_shutdown"),
            Self::ActiveShutdown => write!(f, "active_shutdown"),
            Self::Destroy => write!(f, "destroy"),
        }
    }
}

/// Transition result code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionResult {
    /// Transition succeeded.
    Success,
    /// Transition failed.
    Failure,
    /// Transition is in error state.
    Error,
}

/// Callback handler for lifecycle transitions.
#[async_trait]
pub trait LifecycleCallbacks: Send + Sync {
    /// Called during configure transition.
    async fn on_configure(&mut self) -> Ros2Result<()> {
        Ok(())
    }

    /// Called during cleanup transition.
    async fn on_cleanup(&mut self) -> Ros2Result<()> {
        Ok(())
    }

    /// Called during activate transition.
    async fn on_activate(&mut self) -> Ros2Result<()> {
        Ok(())
    }

    /// Called during deactivate transition.
    async fn on_deactivate(&mut self) -> Ros2Result<()> {
        Ok(())
    }

    /// Called during shutdown transition.
    async fn on_shutdown(&mut self) -> Ros2Result<()> {
        Ok(())
    }

    /// Called when entering error state.
    async fn on_error(&mut self, _error: &str) -> Ros2Result<()> {
        Ok(())
    }
}

/// A managed lifecycle node.
pub struct LifecycleNode {
    /// Node name.
    name: String,
    /// Current lifecycle state.
    state: RwLock<LifecycleState>,
    /// Callbacks for state transitions.
    callbacks: RwLock<Option<Box<dyn LifecycleCallbacks>>>,
}

impl LifecycleNode {
    /// Create a new lifecycle node.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            state: RwLock::new(LifecycleState::Unconfigured),
            callbacks: RwLock::new(None),
        }
    }

    /// Put callbacks taken for a transition back, unless new ones were set
    /// in the meantime.
    fn restore_callbacks(&self, callbacks: Option<Box<dyn LifecycleCallbacks>>) {
        let mut slot = self.callbacks.write();
        if slot.is_none() {
            *slot = callbacks;
        }
    }

    /// Set the callbacks for lifecycle transitions.
    pub fn set_callbacks(&self, callbacks: Box<dyn LifecycleCallbacks>) {
        *self.callbacks.write() = Some(callbacks);
    }

    /// Get the node name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Get the current lifecycle state.
    pub fn state(&self) -> LifecycleState {
        *self.state.read()
    }

    /// Get available transitions from the current state.
    pub fn get_available_transitions(&self) -> Vec<LifecycleTransition> {
        match self.state() {
            LifecycleState::Unconfigured => {
                vec![
                    LifecycleTransition::Configure,
                    LifecycleTransition::UnconfiguredShutdown,
                ]
            }
            LifecycleState::Inactive => {
                vec![
                    LifecycleTransition::Activate,
                    LifecycleTransition::Cleanup,
                    LifecycleTransition::InactiveShutdown,
                ]
            }
            LifecycleState::Active => {
                vec![
                    LifecycleTransition::Deactivate,
                    LifecycleTransition::ActiveShutdown,
                ]
            }
            _ => vec![],
        }
    }

    /// Trigger a lifecycle transition.
    pub async fn trigger_transition(
        &self,
        transition: LifecycleTransition,
    ) -> Ros2Result<LifecycleState> {
        let current = self.state();

        // Validate transition is allowed
        if !self.get_available_transitions().contains(&transition) {
            return Err(Ros2Error::LifecycleTransitionFailed {
                transition: transition.to_string(),
                reason: format!("Transition not available from state {}", current),
            });
        }

        info!(
            node = %self.name,
            from = %current,
            transition = %transition,
            "Triggering lifecycle transition"
        );

        // Execute transition
        let result = self.execute_transition(transition).await;

        match result {
            Ok(new_state) => {
                info!(
                    node = %self.name,
                    state = %new_state,
                    "Lifecycle transition completed"
                );
                Ok(new_state)
            }
            Err(e) => {
                warn!(
                    node = %self.name,
                    error = %e,
                    "Lifecycle transition failed"
                );
                Err(e)
            }
        }
    }

    /// Execute a transition and update state.
    async fn execute_transition(
        &self,
        transition: LifecycleTransition,
    ) -> Ros2Result<LifecycleState> {
        // Set transient state
        let transient_state = match transition {
            LifecycleTransition::Configure => LifecycleState::Configuring,
            LifecycleTransition::Cleanup => LifecycleState::CleaningUp,
            LifecycleTransition::Activate => LifecycleState::Activating,
            LifecycleTransition::Deactivate => LifecycleState::Deactivating,
            LifecycleTransition::UnconfiguredShutdown
            | LifecycleTransition::InactiveShutdown
            | LifecycleTransition::ActiveShutdown => LifecycleState::ShuttingDown,
            _ => {
                return Err(Ros2Error::LifecycleTransitionFailed {
                    transition: transition.to_string(),
                    reason: "Unsupported transition".to_string(),
                })
            }
        };

        *self.state.write() = transient_state;

        // Call callback
        // Take the callbacks out of the lock so no guard is held across
        // `.await`; they are put back once the transition completes.
        let mut callbacks = self.callbacks.write().take();
        let callback_result = {
            if let Some(ref mut cb) = callbacks {
                match transition {
                    LifecycleTransition::Configure => cb.on_configure().await,
                    LifecycleTransition::Cleanup => cb.on_cleanup().await,
                    LifecycleTransition::Activate => cb.on_activate().await,
                    LifecycleTransition::Deactivate => cb.on_deactivate().await,
                    LifecycleTransition::UnconfiguredShutdown
                    | LifecycleTransition::InactiveShutdown
                    | LifecycleTransition::ActiveShutdown => cb.on_shutdown().await,
                    _ => Ok(()),
                }
            } else {
                Ok(())
            }
        };

        // Determine final state
        let new_state = match callback_result {
            Ok(()) => match transition {
                LifecycleTransition::Configure => LifecycleState::Inactive,
                LifecycleTransition::Cleanup => LifecycleState::Unconfigured,
                LifecycleTransition::Activate => LifecycleState::Active,
                LifecycleTransition::Deactivate => LifecycleState::Inactive,
                LifecycleTransition::UnconfiguredShutdown
                | LifecycleTransition::InactiveShutdown
                | LifecycleTransition::ActiveShutdown => LifecycleState::Finalized,
                _ => LifecycleState::ErrorProcessing,
            },
            Err(e) => {
                // Notify error callback
                if let Some(ref mut cb) = callbacks {
                    let _ = cb.on_error(&e.to_string()).await;
                }
                self.restore_callbacks(callbacks);
                return Err(e);
            }
        };
        self.restore_callbacks(callbacks);

        *self.state.write() = new_state;
        Ok(new_state)
    }

    /// Convenience method: configure the node.
    pub async fn configure(&self) -> Ros2Result<()> {
        self.trigger_transition(LifecycleTransition::Configure)
            .await?;
        Ok(())
    }

    /// Convenience method: activate the node.
    pub async fn activate(&self) -> Ros2Result<()> {
        self.trigger_transition(LifecycleTransition::Activate)
            .await?;
        Ok(())
    }

    /// Convenience method: deactivate the node.
    pub async fn deactivate(&self) -> Ros2Result<()> {
        self.trigger_transition(LifecycleTransition::Deactivate)
            .await?;
        Ok(())
    }

    /// Convenience method: cleanup the node.
    pub async fn cleanup(&self) -> Ros2Result<()> {
        self.trigger_transition(LifecycleTransition::Cleanup)
            .await?;
        Ok(())
    }

    /// Convenience method: shutdown the node.
    pub async fn shutdown(&self) -> Ros2Result<()> {
        let transition = match self.state() {
            LifecycleState::Unconfigured => LifecycleTransition::UnconfiguredShutdown,
            LifecycleState::Inactive => LifecycleTransition::InactiveShutdown,
            LifecycleState::Active => LifecycleTransition::ActiveShutdown,
            _ => return Ok(()),
        };
        self.trigger_transition(transition).await?;
        Ok(())
    }
}

impl std::fmt::Debug for LifecycleNode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LifecycleNode")
            .field("name", &self.name)
            .field("state", &self.state())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(dead_code)]
    struct TestCallbacks {
        configure_called: bool,
        activate_called: bool,
    }

    #[async_trait]
    impl LifecycleCallbacks for TestCallbacks {
        async fn on_configure(&mut self) -> Ros2Result<()> {
            self.configure_called = true;
            Ok(())
        }

        async fn on_activate(&mut self) -> Ros2Result<()> {
            self.activate_called = true;
            Ok(())
        }
    }

    #[test]
    fn test_lifecycle_state_display() {
        assert_eq!(LifecycleState::Active.to_string(), "active");
        assert_eq!(LifecycleState::Inactive.to_string(), "inactive");
    }

    #[test]
    fn test_lifecycle_node_creation() {
        let node = LifecycleNode::new("test_node");
        assert_eq!(node.name(), "test_node");
        assert_eq!(node.state(), LifecycleState::Unconfigured);
    }

    #[test]
    fn test_available_transitions() {
        let node = LifecycleNode::new("test");
        let transitions = node.get_available_transitions();
        assert!(transitions.contains(&LifecycleTransition::Configure));
        assert!(!transitions.contains(&LifecycleTransition::Activate));
    }

    #[tokio::test]
    async fn test_lifecycle_transitions() {
        let node = LifecycleNode::new("test");

        // Configure
        node.configure().await.unwrap();
        assert_eq!(node.state(), LifecycleState::Inactive);

        // Activate
        node.activate().await.unwrap();
        assert_eq!(node.state(), LifecycleState::Active);

        // Deactivate
        node.deactivate().await.unwrap();
        assert_eq!(node.state(), LifecycleState::Inactive);

        // Cleanup
        node.cleanup().await.unwrap();
        assert_eq!(node.state(), LifecycleState::Unconfigured);
    }

    #[tokio::test]
    async fn test_invalid_transition() {
        let node = LifecycleNode::new("test");

        // Can't activate from unconfigured
        let result = node.activate().await;
        assert!(result.is_err());
    }
}
