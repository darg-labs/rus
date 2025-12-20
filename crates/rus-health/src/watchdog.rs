//! Watchdog timer implementation.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Notify;
use tracing::{error, warn};

/// Handle for kicking the watchdog from component code.
#[derive(Clone)]
pub struct WatchdogHandle {
    last_kick: Arc<AtomicU64>,
    notify: Arc<Notify>,
}

impl WatchdogHandle {
    /// Kick the watchdog to indicate the component is alive.
    pub fn kick(&self) {
        let now = Instant::now().elapsed().as_nanos() as u64;
        self.last_kick.store(now, Ordering::Relaxed);
        self.notify.notify_one();
    }
}

/// Watchdog callback type.
pub type WatchdogCallback = Box<dyn Fn(&str) + Send + Sync>;

/// Watchdog timer for component liveness monitoring.
#[derive(Debug)]
pub struct Watchdog {
    component: String,
    timeout: Duration,
    last_kick: Arc<AtomicU64>,
    notify: Arc<Notify>,
    started_at: Instant,
    triggered: Arc<AtomicBool>,
}

impl Watchdog {
    /// Create a new watchdog.
    #[must_use]
    pub fn new(component: String, timeout: Duration) -> Self {
        Self {
            component,
            timeout,
            last_kick: Arc::new(AtomicU64::new(0)),
            notify: Arc::new(Notify::new()),
            started_at: Instant::now(),
            triggered: Arc::new(AtomicBool::new(false)),
        }
    }

    /// Get a handle for kicking the watchdog.
    #[must_use]
    pub fn handle(&self) -> WatchdogHandle {
        WatchdogHandle {
            last_kick: self.last_kick.clone(),
            notify: self.notify.clone(),
        }
    }

    /// Get the component name.
    #[must_use]
    pub fn component(&self) -> &str {
        &self.component
    }

    /// Get the timeout duration.
    #[must_use]
    pub fn timeout(&self) -> Duration {
        self.timeout
    }

    /// Check if the watchdog has been triggered.
    #[must_use]
    pub fn is_triggered(&self) -> bool {
        self.triggered.load(Ordering::Relaxed)
    }

    /// Check if the watchdog has timed out.
    ///
    /// Returns `true` if the timeout has elapsed since the last kick.
    pub fn check(&self) -> bool {
        let last = self.last_kick.load(Ordering::Relaxed);
        let elapsed = if last == 0 {
            // No kicks yet - use time since start
            self.started_at.elapsed()
        } else {
            // Time since last kick
            let now_nanos = self.started_at.elapsed().as_nanos() as u64;
            Duration::from_nanos(now_nanos.saturating_sub(last))
        };

        if elapsed > self.timeout {
            if !self.triggered.swap(true, Ordering::Relaxed) {
                error!(
                    component = %self.component,
                    timeout_ms = self.timeout.as_millis(),
                    elapsed_ms = elapsed.as_millis(),
                    "Watchdog timeout triggered"
                );
            }
            true
        } else {
            false
        }
    }

    /// Reset the watchdog state.
    pub fn reset(&self) {
        self.triggered.store(false, Ordering::Relaxed);
        self.last_kick.store(
            self.started_at.elapsed().as_nanos() as u64,
            Ordering::Relaxed,
        );
    }

    /// Wait for the next kick or timeout.
    ///
    /// Returns `true` if a kick was received, `false` if timeout occurred.
    pub async fn wait(&self) -> bool {
        let timeout_result =
            tokio::time::timeout(self.timeout, self.notify.notified()).await;
        timeout_result.is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_watchdog_creation() {
        let wd = Watchdog::new("test".to_string(), Duration::from_secs(1));
        assert_eq!(wd.component(), "test");
        assert_eq!(wd.timeout(), Duration::from_secs(1));
        assert!(!wd.is_triggered());
    }

    #[test]
    fn test_watchdog_kick() {
        let wd = Watchdog::new("test".to_string(), Duration::from_secs(10));
        let handle = wd.handle();

        handle.kick();
        assert!(!wd.check()); // Should not timeout immediately after kick
    }

    #[test]
    fn test_watchdog_timeout() {
        let wd = Watchdog::new("test".to_string(), Duration::from_millis(1));

        // Wait for timeout
        std::thread::sleep(Duration::from_millis(10));

        assert!(wd.check());
        assert!(wd.is_triggered());
    }

    #[test]
    fn test_watchdog_reset() {
        let wd = Watchdog::new("test".to_string(), Duration::from_millis(1));

        std::thread::sleep(Duration::from_millis(10));
        assert!(wd.check());
        assert!(wd.is_triggered());

        wd.reset();
        assert!(!wd.is_triggered());
        assert!(!wd.check()); // Should not timeout immediately after reset
    }

    #[tokio::test]
    async fn test_watchdog_wait_kick() {
        let wd = Watchdog::new("test".to_string(), Duration::from_secs(10));
        let handle = wd.handle();

        // Spawn a task to kick the watchdog
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(10)).await;
            handle.kick();
        });

        let result = wd.wait().await;
        assert!(result); // Should receive kick
    }

    #[tokio::test]
    async fn test_watchdog_wait_timeout() {
        let wd = Watchdog::new("test".to_string(), Duration::from_millis(10));

        let result = wd.wait().await;
        assert!(!result); // Should timeout
    }
}
