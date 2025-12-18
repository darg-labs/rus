//! Executor affinity definitions for component scheduling.

use std::time::Duration;

/// Executor pool affinity for components.
///
/// Each component declares which executor pool it should run on. The runtime
/// uses this to schedule callbacks with appropriate priority and resources.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ExecutorAffinity {
    /// Real-time control loops.
    ///
    /// - Scheduling: SCHED_FIFO (when available)
    /// - Threads: 2 (default)
    /// - Deadline: 1ms (default)
    /// - Use for: Motion control, safety monitors
    Control,

    /// Sensor processing.
    ///
    /// - Scheduling: nice -10
    /// - Threads: 4 (default)
    /// - Deadline: 10ms (default)
    /// - Use for: SLAM, object detection, sensor fusion
    Perception,

    /// Planning and reasoning.
    ///
    /// - Scheduling: nice 0 (normal)
    /// - Threads: 2 (default)
    /// - Deadline: none
    /// - Use for: Path planning, LLM calls, skill execution
    Cognitive,

    /// Background learning tasks.
    ///
    /// - Scheduling: nice 10 (low priority)
    /// - Threads: 1 (default)
    /// - Deadline: none
    /// - Use for: Experience logging, feature extraction
    Learning,

    /// Reserved for ROS bridge operations.
    ///
    /// - Scheduling: nice 10
    /// - Threads: 2 (fixed)
    /// - Deadline: none
    /// - Use for: DDS I/O, serialization (internal use only)
    RosBridge,
}

impl Default for ExecutorAffinity {
    fn default() -> Self {
        Self::Cognitive
    }
}

impl ExecutorAffinity {
    /// Get the default thread count for this executor type.
    #[must_use]
    pub const fn default_thread_count(&self) -> usize {
        match self {
            Self::Control => 2,
            Self::Perception => 4,
            Self::Cognitive => 2,
            Self::Learning => 1,
            Self::RosBridge => 2,
        }
    }

    /// Get the default deadline for this executor type, if any.
    #[must_use]
    pub const fn default_deadline(&self) -> Option<Duration> {
        match self {
            Self::Control => Some(Duration::from_micros(1000)),
            Self::Perception => Some(Duration::from_micros(10000)),
            Self::Cognitive | Self::Learning | Self::RosBridge => None,
        }
    }

    /// Get the nice value for this executor type (Unix only).
    #[must_use]
    pub const fn nice_value(&self) -> i32 {
        match self {
            Self::Control => -20, // Highest priority (requires CAP_SYS_NICE)
            Self::Perception => -10,
            Self::Cognitive => 0,
            Self::Learning | Self::RosBridge => 10,
        }
    }

    /// Check if this executor type uses real-time scheduling.
    #[must_use]
    pub const fn is_realtime(&self) -> bool {
        matches!(self, Self::Control)
    }

    /// Get a human-readable name for this executor type.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Control => "control",
            Self::Perception => "perception",
            Self::Cognitive => "cognitive",
            Self::Learning => "learning",
            Self::RosBridge => "ros_bridge",
        }
    }
}

impl std::fmt::Display for ExecutorAffinity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_is_cognitive() {
        assert_eq!(ExecutorAffinity::default(), ExecutorAffinity::Cognitive);
    }

    #[test]
    fn test_thread_counts() {
        assert_eq!(ExecutorAffinity::Control.default_thread_count(), 2);
        assert_eq!(ExecutorAffinity::Perception.default_thread_count(), 4);
        assert_eq!(ExecutorAffinity::Cognitive.default_thread_count(), 2);
        assert_eq!(ExecutorAffinity::Learning.default_thread_count(), 1);
        assert_eq!(ExecutorAffinity::RosBridge.default_thread_count(), 2);
    }

    #[test]
    fn test_deadlines() {
        assert!(ExecutorAffinity::Control.default_deadline().is_some());
        assert!(ExecutorAffinity::Perception.default_deadline().is_some());
        assert!(ExecutorAffinity::Cognitive.default_deadline().is_none());
        assert!(ExecutorAffinity::Learning.default_deadline().is_none());
    }

    #[test]
    fn test_realtime() {
        assert!(ExecutorAffinity::Control.is_realtime());
        assert!(!ExecutorAffinity::Perception.is_realtime());
        assert!(!ExecutorAffinity::Cognitive.is_realtime());
    }
}
