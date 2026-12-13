//! Core runtime struct tying all subsystems together.

use anyhow::{Context, Result};
use rus_bus::TopicRegistry;
use rus_config::Manifest;
use rus_executor::ExecutorSet;
use rus_health::HealthMonitor;
use rus_ros2::{BridgeConfig, Ros2Bridge};
use std::sync::Arc;
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;
use tracing::{error, info, warn};

/// Runtime state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeState {
    /// Runtime is initializing.
    Initializing,
    /// Runtime is configured and ready to start.
    Configured,
    /// Runtime is running.
    Running,
    /// Runtime is shutting down.
    ShuttingDown,
    /// Runtime has stopped.
    Stopped,
}

impl std::fmt::Display for RuntimeState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Initializing => write!(f, "initializing"),
            Self::Configured => write!(f, "configured"),
            Self::Running => write!(f, "running"),
            Self::ShuttingDown => write!(f, "shutting_down"),
            Self::Stopped => write!(f, "stopped"),
        }
    }
}

/// The RUS Runtime - ties all subsystems together.
pub struct Runtime {
    /// Runtime configuration manifest.
    manifest: Manifest,
    /// Topic registry for internal message passing.
    topic_registry: Arc<TopicRegistry>,
    /// Executor pools for different priority levels.
    executor_set: ExecutorSet,
    /// Health monitoring system.
    health_monitor: Arc<HealthMonitor>,
    /// ROS 2 compatibility bridge (optional).
    ros2_bridge: Option<Arc<Ros2Bridge>>,
    /// Cancellation token for graceful shutdown.
    cancel_token: CancellationToken,
    /// Current runtime state.
    state: RuntimeState,
    /// Shutdown signal sender.
    shutdown_tx: broadcast::Sender<()>,
}

impl Runtime {
    /// Create a new runtime from a manifest.
    ///
    /// # Errors
    ///
    /// Returns an error if any subsystem fails to initialize.
    pub fn new(manifest: Manifest) -> Result<Self> {
        info!(name = %manifest.runtime.name, "Initializing RUS Runtime");

        // Initialize topic registry
        let topic_registry = Arc::new(TopicRegistry::new());
        info!("Topic registry initialized");

        // Initialize executor pools
        let executor_set =
            ExecutorSet::new(&manifest.executors).context("Failed to initialize executor pools")?;
        info!("Executor pools initialized");

        // Initialize health monitor
        let health_monitor = Arc::new(HealthMonitor::new(&manifest.health));
        info!("Health monitor initialized");

        // Initialize ROS 2 bridge if enabled
        let ros2_bridge = if manifest.ros2.enabled {
            let bridge_config = BridgeConfig {
                node_name: manifest.runtime.name.clone(),
                namespace: manifest.ros2.namespace.clone(),
                domain_id: manifest.runtime.ros_domain_id,
                enable_lifecycle: manifest.ros2.lifecycle_enabled,
                enable_parameters: manifest.ros2.parameters_enabled,
                topic_bridges: Vec::new(), // Will be configured later
            };

            let bridge = Ros2Bridge::new(
                bridge_config,
                topic_registry.clone(),
                health_monitor.clone(),
            )
            .context("Failed to initialize ROS 2 bridge")?;

            info!(
                namespace = %manifest.ros2.namespace,
                domain_id = manifest.runtime.ros_domain_id,
                "ROS 2 bridge initialized"
            );

            Some(Arc::new(bridge))
        } else {
            info!("ROS 2 bridge disabled in configuration");
            None
        };

        // Create cancellation token and shutdown channel
        let cancel_token = CancellationToken::new();
        let (shutdown_tx, _) = broadcast::channel(1);

        Ok(Self {
            manifest,
            topic_registry,
            executor_set,
            health_monitor,
            ros2_bridge,
            cancel_token,
            state: RuntimeState::Configured,
            shutdown_tx,
        })
    }

    /// Get the runtime name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.manifest.runtime.name
    }

    /// Get the current runtime state.
    #[must_use]
    pub fn state(&self) -> RuntimeState {
        self.state
    }

    /// Get a reference to the topic registry.
    #[must_use]
    pub fn topic_registry(&self) -> &Arc<TopicRegistry> {
        &self.topic_registry
    }

    /// Get a reference to the executor set.
    #[must_use]
    pub fn executor_set(&self) -> &ExecutorSet {
        &self.executor_set
    }

    /// Get a reference to the health monitor.
    #[must_use]
    pub fn health_monitor(&self) -> &Arc<HealthMonitor> {
        &self.health_monitor
    }

    /// Get a reference to the manifest.
    #[must_use]
    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    /// Get a reference to the ROS 2 bridge (if enabled).
    #[must_use]
    pub fn ros2_bridge(&self) -> Option<&Arc<Ros2Bridge>> {
        self.ros2_bridge.as_ref()
    }

    /// Get the cancellation token.
    #[must_use]
    pub fn cancel_token(&self) -> &CancellationToken {
        &self.cancel_token
    }

    /// Subscribe to shutdown notifications.
    #[must_use]
    pub fn subscribe_shutdown(&self) -> broadcast::Receiver<()> {
        self.shutdown_tx.subscribe()
    }

    /// Run the runtime until shutdown is signaled.
    ///
    /// This is the main entry point for starting the runtime.
    pub async fn run(&mut self) -> Result<()> {
        info!(name = %self.name(), "Starting runtime");
        self.state = RuntimeState::Running;

        // Set up health monitor failure callback
        let shutdown_tx = self.shutdown_tx.clone();
        let cancel_token = self.cancel_token.clone();
        self.health_monitor
            .set_failure_callback(move |component, action| {
                use rus_config::FailureAction;
                match action {
                    FailureAction::Shutdown => {
                        error!(
                            component = component,
                            "Critical failure - initiating shutdown"
                        );
                        cancel_token.cancel();
                        let _ = shutdown_tx.send(());
                    }
                    FailureAction::SafeState => {
                        warn!(component = component, "Entering safe state");
                        // TODO: Implement safe state logic
                    }
                    FailureAction::Restart => {
                        warn!(component = component, "Component restart requested");
                        // TODO: Implement component restart
                    }
                }
            });

        // Start ROS 2 bridge if enabled
        let ros2_handle = if let Some(bridge) = &self.ros2_bridge {
            let bridge = bridge.clone();
            let cancel = self.cancel_token.clone();
            Some(tokio::spawn(async move {
                if let Err(e) = bridge.spin(cancel).await {
                    error!(error = %e, "ROS 2 bridge error");
                }
            }))
        } else {
            None
        };

        // Main runtime loop
        let health_check_interval = tokio::time::Duration::from_secs(1);
        let mut health_check_timer = tokio::time::interval(health_check_interval);

        loop {
            tokio::select! {
                _ = self.cancel_token.cancelled() => {
                    info!("Cancellation requested, initiating shutdown");
                    break;
                }
                _ = health_check_timer.tick() => {
                    self.perform_health_check();
                }
            }
        }

        // Wait for ROS 2 bridge to stop
        if let Some(handle) = ros2_handle {
            let _ = handle.await;
            info!("ROS 2 bridge stopped");
        }

        self.shutdown().await
    }

    /// Perform periodic health checks.
    fn perform_health_check(&self) {
        // Check watchdogs
        let timed_out = self.health_monitor.check_watchdogs();
        for component in timed_out {
            warn!(component = %component, "Watchdog timeout detected");
            self.health_monitor
                .report_failure(&component, "Watchdog timeout");
        }

        // Log executor stats periodically
        let stats = self.executor_set.stats();
        if stats.total_active_tasks() > 0 {
            tracing::debug!(active_tasks = stats.total_active_tasks(), "Executor stats");
        }
    }

    /// Request runtime shutdown.
    pub fn request_shutdown(&self) {
        info!("Shutdown requested");
        self.cancel_token.cancel();
        let _ = self.shutdown_tx.send(());
    }

    /// Perform graceful shutdown.
    async fn shutdown(&mut self) -> Result<()> {
        info!(name = %self.name(), "Shutting down runtime");
        self.state = RuntimeState::ShuttingDown;

        // Signal shutdown to all executors
        self.executor_set.shutdown_all();

        // Wait for active tasks to complete (with timeout)
        let shutdown_timeout = tokio::time::Duration::from_secs(5);
        let shutdown_deadline = tokio::time::Instant::now() + shutdown_timeout;

        while !self.executor_set.is_idle() {
            if tokio::time::Instant::now() > shutdown_deadline {
                warn!("Shutdown timeout exceeded, forcing termination");
                break;
            }
            tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;
        }

        // Clear topic registry
        self.topic_registry.clear();

        self.state = RuntimeState::Stopped;
        info!(name = %self.name(), "Runtime stopped");

        Ok(())
    }
}

impl std::fmt::Debug for Runtime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Runtime")
            .field("name", &self.manifest.runtime.name)
            .field("state", &self.state)
            .field("topics", &self.topic_registry.len())
            .field("components", &self.health_monitor.component_count())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_manifest() -> Manifest {
        Manifest::minimal("test_runtime")
    }

    #[test]
    fn test_runtime_creation() {
        let manifest = test_manifest();
        let runtime = Runtime::new(manifest).unwrap();

        assert_eq!(runtime.name(), "test_runtime");
        assert_eq!(runtime.state(), RuntimeState::Configured);
    }

    #[test]
    fn test_runtime_state_display() {
        assert_eq!(RuntimeState::Running.to_string(), "running");
        assert_eq!(RuntimeState::ShuttingDown.to_string(), "shutting_down");
    }

    #[test]
    fn test_runtime_shutdown() {
        // Note: Not using #[tokio::test] because Runtime creates its own executor pools
        // which can't be nested inside another tokio runtime
        let manifest = test_manifest();
        let runtime = Runtime::new(manifest).unwrap();

        // Request shutdown
        runtime.request_shutdown();

        // Should be cancelled
        assert!(runtime.cancel_token().is_cancelled());
    }
}
