//! Component trait and lifecycle definitions.

use crate::context::ComponentContext;
use crate::error::ComponentError;
use crate::executor::ExecutorAffinity;
use async_trait::async_trait;
use std::time::Duration;

/// Component lifecycle states following the ROS 2 managed lifecycle model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ComponentState {
    /// Initial state before configuration.
    Unconfigured,
    /// Configured but not active.
    Inactive,
    /// Running and processing.
    Active,
    /// Shutdown complete.
    Finalized,
}

impl ComponentState {
    /// Check if the component is in a running state.
    #[must_use]
    pub const fn is_active(&self) -> bool {
        matches!(self, Self::Active)
    }

    /// Check if the component can be activated from this state.
    #[must_use]
    pub const fn can_activate(&self) -> bool {
        matches!(self, Self::Inactive)
    }

    /// Check if the component can be deactivated from this state.
    #[must_use]
    pub const fn can_deactivate(&self) -> bool {
        matches!(self, Self::Active)
    }
}

impl std::fmt::Display for ComponentState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unconfigured => write!(f, "unconfigured"),
            Self::Inactive => write!(f, "inactive"),
            Self::Active => write!(f, "active"),
            Self::Finalized => write!(f, "finalized"),
        }
    }
}

/// The fundamental building block trait for runtime components.
///
/// All functional units in the RUS runtime implement this trait. Components:
/// - Declare their executor affinity and optional deadline
/// - Implement lifecycle hooks (init, activate, deactivate, cleanup)
/// - Implement an execute callback that runs on their assigned executor
///
/// # Lifecycle
///
/// ```text
/// Unconfigured ──init()──▶ Inactive ──activate()──▶ Active
///                              ▲                      │
///                              │                      │
///                         deactivate()◀───────────────┘
///                              │
///                              ▼
///                          cleanup()
///                              │
///                              ▼
///                          Finalized
/// ```
///
/// # Example
///
/// ```ignore
/// use rus_core::prelude::*;
///
/// struct MotionController {
///     max_velocity: f64,
/// }
///
/// #[async_trait]
/// impl Component for MotionController {
///     const NAME: &'static str = "motion_controller";
///
///     fn executor(&self) -> ExecutorAffinity {
///         ExecutorAffinity::Control
///     }
///
///     fn deadline(&self) -> Option<Duration> {
///         Some(Duration::from_micros(1000))
///     }
///
///     async fn init(&mut self, ctx: &mut ComponentContext) -> Result<(), ComponentError> {
///         // Initialize resources
///         Ok(())
///     }
///
///     async fn activate(&mut self, ctx: &mut ComponentContext) -> Result<(), ComponentError> {
///         // Start processing
///         Ok(())
///     }
///
///     async fn execute(&mut self, ctx: &mut ComponentContext) -> Result<(), ComponentError> {
///         // Main loop iteration
///         Ok(())
///     }
///
///     async fn deactivate(&mut self, ctx: &mut ComponentContext) -> Result<(), ComponentError> {
///         // Stop processing
///         Ok(())
///     }
///
///     async fn cleanup(&mut self, ctx: &mut ComponentContext) -> Result<(), ComponentError> {
///         // Release resources
///         Ok(())
///     }
/// }
/// ```
#[async_trait]
pub trait Component: Send + Sync + 'static {
    /// Unique identifier for this component type.
    ///
    /// This name is used for:
    /// - Logging and diagnostics
    /// - Configuration lookup
    /// - Health monitoring
    /// - ROS node naming (when bridged)
    const NAME: &'static str;

    /// Returns the executor this component should run on.
    ///
    /// Override this to change from the default (Cognitive) executor.
    fn executor(&self) -> ExecutorAffinity {
        ExecutorAffinity::default()
    }

    /// Optional deadline for callback execution.
    ///
    /// If set, the health monitor will track deadline compliance and
    /// trigger recovery actions if too many consecutive misses occur.
    ///
    /// Returns `None` by default (no deadline monitoring).
    fn deadline(&self) -> Option<Duration> {
        None
    }

    /// Called once during runtime initialization.
    ///
    /// Use this to:
    /// - Allocate resources
    /// - Subscribe to topics
    /// - Load configuration
    ///
    /// Transitions: Unconfigured → Inactive
    async fn init(&mut self, ctx: &mut ComponentContext) -> Result<(), ComponentError>;

    /// Called when transitioning to active state.
    ///
    /// Use this to:
    /// - Start timers
    /// - Begin publishing
    /// - Initialize hardware
    ///
    /// Transitions: Inactive → Active
    async fn activate(&mut self, ctx: &mut ComponentContext) -> Result<(), ComponentError>;

    /// Main execution callback, invoked repeatedly by the executor.
    ///
    /// This is where the component does its work. The runtime calls this
    /// method in a loop while the component is Active.
    ///
    /// For event-driven components, this may just check for and process
    /// incoming messages. For periodic components, the executor handles
    /// the timing.
    async fn execute(&mut self, ctx: &mut ComponentContext) -> Result<(), ComponentError>;

    /// Called when transitioning to inactive state.
    ///
    /// Use this to:
    /// - Stop timers
    /// - Cease publishing
    /// - Disable hardware
    ///
    /// Transitions: Active → Inactive
    async fn deactivate(&mut self, ctx: &mut ComponentContext) -> Result<(), ComponentError>;

    /// Called during shutdown for cleanup.
    ///
    /// Use this to:
    /// - Release resources
    /// - Close connections
    /// - Flush buffers
    ///
    /// Transitions: Inactive → Finalized
    async fn cleanup(&mut self, ctx: &mut ComponentContext) -> Result<(), ComponentError>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_component_state_display() {
        assert_eq!(ComponentState::Unconfigured.to_string(), "unconfigured");
        assert_eq!(ComponentState::Active.to_string(), "active");
    }

    #[test]
    fn test_component_state_transitions() {
        assert!(!ComponentState::Unconfigured.can_activate());
        assert!(ComponentState::Inactive.can_activate());
        assert!(ComponentState::Active.can_deactivate());
        assert!(!ComponentState::Inactive.can_deactivate());
    }

    #[test]
    fn test_component_state_is_active() {
        assert!(!ComponentState::Unconfigured.is_active());
        assert!(!ComponentState::Inactive.is_active());
        assert!(ComponentState::Active.is_active());
        assert!(!ComponentState::Finalized.is_active());
    }
}
