//! Deadline tracking for component callbacks.

use std::time::{Duration, Instant};
use tracing::warn;

/// Information about a deadline violation.
#[derive(Debug, Clone)]
pub struct DeadlineViolation {
    /// Name of the component that violated the deadline.
    pub component: String,
    /// Configured deadline.
    pub deadline: Duration,
    /// Actual execution time.
    pub actual: Duration,
    /// How much the deadline was exceeded by.
    pub exceeded_by: Duration,
    /// When the violation occurred.
    pub timestamp: Instant,
}

/// Tracks deadline compliance for a component.
#[derive(Debug)]
pub struct DeadlineTracker {
    component: String,
    deadline: Duration,
    consecutive_misses: u32,
    total_misses: u64,
    total_executions: u64,
    worst_overrun: Duration,
}

impl DeadlineTracker {
    /// Create a new deadline tracker.
    #[must_use]
    pub fn new(component: String, deadline: Duration) -> Self {
        Self {
            component,
            deadline,
            consecutive_misses: 0,
            total_misses: 0,
            total_executions: 0,
            worst_overrun: Duration::ZERO,
        }
    }

    /// Report an execution and check deadline compliance.
    ///
    /// Returns `Some(violation)` if the deadline was exceeded.
    pub fn report(&mut self, execution_time: Duration) -> Option<DeadlineViolation> {
        self.total_executions += 1;

        if execution_time > self.deadline {
            self.consecutive_misses += 1;
            self.total_misses += 1;

            let exceeded_by = execution_time - self.deadline;
            if exceeded_by > self.worst_overrun {
                self.worst_overrun = exceeded_by;
            }

            warn!(
                component = %self.component,
                deadline_us = self.deadline.as_micros(),
                actual_us = execution_time.as_micros(),
                consecutive_misses = self.consecutive_misses,
                "Deadline exceeded"
            );

            Some(DeadlineViolation {
                component: self.component.clone(),
                deadline: self.deadline,
                actual: execution_time,
                exceeded_by,
                timestamp: Instant::now(),
            })
        } else {
            // Reset consecutive misses on success
            self.consecutive_misses = 0;
            None
        }
    }

    /// Get the number of consecutive deadline misses.
    #[must_use]
    pub fn consecutive_misses(&self) -> u32 {
        self.consecutive_misses
    }

    /// Get the total number of deadline misses.
    #[must_use]
    pub fn total_misses(&self) -> u64 {
        self.total_misses
    }

    /// Get the total number of executions.
    #[must_use]
    pub fn total_executions(&self) -> u64 {
        self.total_executions
    }

    /// Get the deadline compliance rate (0.0 - 1.0).
    #[must_use]
    pub fn compliance_rate(&self) -> f64 {
        if self.total_executions == 0 {
            1.0
        } else {
            let successful = self.total_executions - self.total_misses;
            successful as f64 / self.total_executions as f64
        }
    }

    /// Get the worst overrun observed.
    #[must_use]
    pub fn worst_overrun(&self) -> Duration {
        self.worst_overrun
    }

    /// Get the configured deadline.
    #[must_use]
    pub fn deadline(&self) -> Duration {
        self.deadline
    }

    /// Reset all counters.
    pub fn reset(&mut self) {
        self.consecutive_misses = 0;
        self.total_misses = 0;
        self.total_executions = 0;
        self.worst_overrun = Duration::ZERO;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_deadline_met() {
        let mut tracker = DeadlineTracker::new("test".to_string(), Duration::from_millis(10));

        let violation = tracker.report(Duration::from_millis(5));
        assert!(violation.is_none());
        assert_eq!(tracker.consecutive_misses(), 0);
        assert_eq!(tracker.total_executions(), 1);
    }

    #[test]
    fn test_deadline_exceeded() {
        let mut tracker = DeadlineTracker::new("test".to_string(), Duration::from_millis(10));

        let violation = tracker.report(Duration::from_millis(15));
        assert!(violation.is_some());

        let v = violation.unwrap();
        assert_eq!(v.component, "test");
        assert_eq!(v.exceeded_by, Duration::from_millis(5));
        assert_eq!(tracker.consecutive_misses(), 1);
    }

    #[test]
    fn test_consecutive_misses_reset() {
        let mut tracker = DeadlineTracker::new("test".to_string(), Duration::from_millis(10));

        tracker.report(Duration::from_millis(15)); // miss
        tracker.report(Duration::from_millis(15)); // miss
        assert_eq!(tracker.consecutive_misses(), 2);

        tracker.report(Duration::from_millis(5)); // success
        assert_eq!(tracker.consecutive_misses(), 0);
        assert_eq!(tracker.total_misses(), 2);
    }

    #[test]
    fn test_compliance_rate() {
        let mut tracker = DeadlineTracker::new("test".to_string(), Duration::from_millis(10));

        for _ in 0..8 {
            tracker.report(Duration::from_millis(5)); // success
        }
        for _ in 0..2 {
            tracker.report(Duration::from_millis(15)); // miss
        }

        assert!((tracker.compliance_rate() - 0.8).abs() < 0.001);
    }

    #[test]
    fn test_worst_overrun() {
        let mut tracker = DeadlineTracker::new("test".to_string(), Duration::from_millis(10));

        tracker.report(Duration::from_millis(12)); // 2ms overrun
        tracker.report(Duration::from_millis(20)); // 10ms overrun
        tracker.report(Duration::from_millis(15)); // 5ms overrun

        assert_eq!(tracker.worst_overrun(), Duration::from_millis(10));
    }
}
