//! Central health monitor for all components.

use crate::deadline::{DeadlineTracker, DeadlineViolation};
use crate::watchdog::{Watchdog, WatchdogHandle};
use dashmap::DashMap;
use parking_lot::RwLock;
use rus_config::{FailureAction, HealthConfig};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tracing::{error, info, warn};

/// Health status of a component.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HealthStatus {
    /// Component is healthy.
    Healthy,
    /// Component has minor issues but is functional.
    Degraded,
    /// Component has failed.
    Failed,
    /// Component status is unknown.
    Unknown,
}

impl std::fmt::Display for HealthStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Healthy => write!(f, "healthy"),
            Self::Degraded => write!(f, "degraded"),
            Self::Failed => write!(f, "failed"),
            Self::Unknown => write!(f, "unknown"),
        }
    }
}

/// Health information for a single component.
#[derive(Debug)]
pub struct ComponentHealth {
    /// Component name.
    pub name: String,
    /// Current health status.
    pub status: HealthStatus,
    /// Deadline tracker (if component has deadline).
    deadline_tracker: Option<DeadlineTracker>,
    /// Watchdog (if enabled).
    watchdog: Option<Watchdog>,
    /// Number of restart attempts.
    restart_count: u32,
    /// Last status change time.
    last_status_change: Instant,
}

impl ComponentHealth {
    /// Create new health info for a component.
    fn new(name: String, deadline: Option<Duration>, watchdog_timeout: Option<Duration>) -> Self {
        let deadline_tracker = deadline.map(|d| DeadlineTracker::new(name.clone(), d));
        let watchdog = watchdog_timeout.map(|t| Watchdog::new(name.clone(), t));

        Self {
            name,
            status: HealthStatus::Unknown,
            deadline_tracker,
            watchdog,
            restart_count: 0,
            last_status_change: Instant::now(),
        }
    }

    /// Get a watchdog handle if available.
    pub fn watchdog_handle(&self) -> Option<WatchdogHandle> {
        self.watchdog.as_ref().map(|w| w.handle())
    }

    /// Update status and track changes.
    fn set_status(&mut self, status: HealthStatus) {
        if self.status != status {
            self.status = status;
            self.last_status_change = Instant::now();
        }
    }
}

/// Central health monitor for the runtime.
pub struct HealthMonitor {
    config: HealthConfig,
    components: DashMap<String, Arc<RwLock<ComponentHealth>>>,
    #[allow(clippy::type_complexity)]
    failure_callback: RwLock<Option<Box<dyn Fn(&str, FailureAction) + Send + Sync>>>,
}

impl HealthMonitor {
    /// Create a new health monitor.
    #[must_use]
    pub fn new(config: &HealthConfig) -> Self {
        Self {
            config: config.clone(),
            components: DashMap::new(),
            failure_callback: RwLock::new(None),
        }
    }

    /// Register a component for health monitoring.
    pub fn register_component(
        &self,
        name: &str,
        deadline: Option<Duration>,
    ) -> Option<WatchdogHandle> {
        let watchdog_timeout = if self.config.enabled {
            Some(Duration::from_millis(self.config.watchdog_timeout_ms))
        } else {
            None
        };

        let health = ComponentHealth::new(name.to_string(), deadline, watchdog_timeout);
        let handle = health.watchdog_handle();

        self.components
            .insert(name.to_string(), Arc::new(RwLock::new(health)));

        info!(
            component = name,
            "Registered component for health monitoring"
        );
        handle
    }

    /// Unregister a component.
    pub fn unregister_component(&self, name: &str) {
        self.components.remove(name);
        info!(
            component = name,
            "Unregistered component from health monitoring"
        );
    }

    /// Report a successful execution.
    pub fn report_execution(&self, name: &str, execution_time: Duration) {
        if let Some(health_ref) = self.components.get(name) {
            let mut health = health_ref.write();

            // Check deadline
            if let Some(tracker) = &mut health.deadline_tracker {
                if let Some(violation) = tracker.report(execution_time) {
                    self.handle_deadline_violation(&health, &violation);
                }
            }

            // Kick watchdog
            if let Some(watchdog) = &health.watchdog {
                watchdog.handle().kick();
            }

            // Update status if needed
            if health.status == HealthStatus::Unknown {
                health.set_status(HealthStatus::Healthy);
            }
        }
    }

    /// Report a component failure.
    pub fn report_failure(&self, name: &str, error: &str) {
        if let Some(health_ref) = self.components.get(name) {
            let mut health = health_ref.write();
            health.set_status(HealthStatus::Failed);
            health.restart_count += 1;

            error!(
                component = name,
                error = error,
                restart_count = health.restart_count,
                "Component failure reported"
            );

            // Trigger failure action
            self.trigger_failure_action(name, &health);
        }
    }

    /// Mark a component as healthy.
    pub fn mark_healthy(&self, name: &str) {
        if let Some(health_ref) = self.components.get(name) {
            let mut health = health_ref.write();
            health.set_status(HealthStatus::Healthy);
        }
    }

    /// Mark a component as degraded.
    pub fn mark_degraded(&self, name: &str) {
        if let Some(health_ref) = self.components.get(name) {
            let mut health = health_ref.write();
            health.set_status(HealthStatus::Degraded);
            warn!(component = name, "Component marked as degraded");
        }
    }

    /// Get the health status of a component.
    #[must_use]
    pub fn status(&self, name: &str) -> HealthStatus {
        self.components
            .get(name)
            .map(|h| h.read().status)
            .unwrap_or(HealthStatus::Unknown)
    }

    /// Get health status of all components.
    #[must_use]
    pub fn all_status(&self) -> Vec<(String, HealthStatus)> {
        self.components
            .iter()
            .map(|entry| {
                let health = entry.value().read();
                (health.name.clone(), health.status)
            })
            .collect()
    }

    /// Check if all components are healthy.
    #[must_use]
    pub fn is_all_healthy(&self) -> bool {
        self.components
            .iter()
            .all(|entry| entry.value().read().status == HealthStatus::Healthy)
    }

    /// Get the number of registered components.
    #[must_use]
    pub fn component_count(&self) -> usize {
        self.components.len()
    }

    /// Set a callback for failure events.
    pub fn set_failure_callback<F>(&self, callback: F)
    where
        F: Fn(&str, FailureAction) + Send + Sync + 'static,
    {
        *self.failure_callback.write() = Some(Box::new(callback));
    }

    /// Check all watchdogs and return components that have timed out.
    #[must_use]
    pub fn check_watchdogs(&self) -> Vec<String> {
        let mut timed_out = Vec::new();

        for entry in self.components.iter() {
            let health = entry.value().read();
            if let Some(watchdog) = &health.watchdog {
                if watchdog.check() {
                    timed_out.push(health.name.clone());
                }
            }
        }

        timed_out
    }

    /// Handle a deadline violation.
    fn handle_deadline_violation(&self, health: &ComponentHealth, violation: &DeadlineViolation) {
        if let Some(tracker) = &health.deadline_tracker {
            if tracker.consecutive_misses() >= self.config.max_deadline_misses {
                warn!(
                    component = %violation.component,
                    consecutive_misses = tracker.consecutive_misses(),
                    max_allowed = self.config.max_deadline_misses,
                    "Too many consecutive deadline misses"
                );
                // Could trigger failure action here
            }
        }
    }

    /// Trigger the configured failure action.
    fn trigger_failure_action(&self, name: &str, health: &ComponentHealth) {
        let action = if health.restart_count > self.config.max_restart_attempts {
            // Escalate if too many restarts
            match self.config.failure_action {
                FailureAction::Restart => FailureAction::SafeState,
                other => other,
            }
        } else {
            self.config.failure_action
        };

        info!(
            component = name,
            action = %action,
            "Triggering failure action"
        );

        if let Some(callback) = self.failure_callback.read().as_ref() {
            callback(name, action);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_config() -> HealthConfig {
        HealthConfig {
            enabled: true,
            watchdog_timeout_ms: 1000,
            max_deadline_misses: 3,
            failure_action: FailureAction::Restart,
            max_restart_attempts: 3,
            publish_diagnostics: false,
            diagnostics_rate_hz: 1.0,
        }
    }

    #[test]
    fn test_register_component() {
        let monitor = HealthMonitor::new(&test_config());

        let handle = monitor.register_component("test", Some(Duration::from_millis(10)));
        assert!(handle.is_some());
        assert_eq!(monitor.component_count(), 1);
        assert_eq!(monitor.status("test"), HealthStatus::Unknown);
    }

    #[test]
    fn test_report_execution() {
        let monitor = HealthMonitor::new(&test_config());
        monitor.register_component("test", Some(Duration::from_millis(10)));

        monitor.report_execution("test", Duration::from_millis(5));
        assert_eq!(monitor.status("test"), HealthStatus::Healthy);
    }

    #[test]
    fn test_report_failure() {
        let monitor = HealthMonitor::new(&test_config());
        monitor.register_component("test", None);

        monitor.report_failure("test", "Something went wrong");
        assert_eq!(monitor.status("test"), HealthStatus::Failed);
    }

    #[test]
    fn test_mark_degraded() {
        let monitor = HealthMonitor::new(&test_config());
        monitor.register_component("test", None);

        monitor.mark_healthy("test");
        assert_eq!(monitor.status("test"), HealthStatus::Healthy);

        monitor.mark_degraded("test");
        assert_eq!(monitor.status("test"), HealthStatus::Degraded);
    }

    #[test]
    fn test_all_healthy() {
        let monitor = HealthMonitor::new(&test_config());
        monitor.register_component("a", None);
        monitor.register_component("b", None);

        monitor.mark_healthy("a");
        monitor.mark_healthy("b");
        assert!(monitor.is_all_healthy());

        monitor.mark_degraded("a");
        assert!(!monitor.is_all_healthy());
    }

    #[test]
    fn test_unregister() {
        let monitor = HealthMonitor::new(&test_config());
        monitor.register_component("test", None);
        assert_eq!(monitor.component_count(), 1);

        monitor.unregister_component("test");
        assert_eq!(monitor.component_count(), 0);
    }

    #[test]
    fn test_failure_callback() {
        use std::sync::atomic::{AtomicBool, Ordering};

        let called = Arc::new(AtomicBool::new(false));
        let called_clone = called.clone();

        let monitor = HealthMonitor::new(&test_config());
        monitor.set_failure_callback(move |_name, _action| {
            called_clone.store(true, Ordering::Relaxed);
        });

        monitor.register_component("test", None);
        monitor.report_failure("test", "error");

        assert!(called.load(Ordering::Relaxed));
    }
}
