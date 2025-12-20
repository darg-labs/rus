//! Multi-priority executor pools for the RUS runtime.
//!
//! This crate provides specialized async executor pools with different
//! priorities and scheduling characteristics:
//!
//! - **Control**: Real-time scheduling for motion control (SCHED_FIFO when available)
//! - **Perception**: Elevated priority for sensor processing
//! - **Cognitive**: Normal priority for planning and reasoning
//! - **Learning**: Low priority for background tasks
//! - **RosBridge**: Low priority for ROS I/O operations
//!
//! # Example
//!
//! ```ignore
//! use rus_executor::{ExecutorSet, ExecutorConfig};
//! use rus_config::ExecutorsConfig;
//!
//! let config = ExecutorsConfig::default();
//! let executors = ExecutorSet::new(&config)?;
//!
//! executors.spawn_on(ExecutorAffinity::Control, async {
//!     // Real-time task
//! });
//! ```

pub mod pool;
pub mod priority;
pub mod set;

pub use pool::{ExecutorPool, PoolHandle, TaskHandle};
pub use priority::set_thread_priority;
pub use set::ExecutorSet;

use rus_core::ExecutorAffinity;
use std::time::Duration;

/// Configuration for an individual executor pool.
#[derive(Debug, Clone)]
pub struct PoolConfig {
    /// Executor affinity type.
    pub affinity: ExecutorAffinity,
    /// Number of worker threads.
    pub thread_count: usize,
    /// Default deadline for tasks (if any).
    pub default_deadline: Option<Duration>,
    /// CPU core affinity (if configured).
    pub core_affinity: Option<Vec<usize>>,
}

impl PoolConfig {
    /// Create a new pool configuration.
    #[must_use]
    pub fn new(affinity: ExecutorAffinity, thread_count: usize) -> Self {
        Self {
            affinity,
            thread_count,
            default_deadline: affinity.default_deadline(),
            core_affinity: None,
        }
    }

    /// Set core affinity for this pool.
    #[must_use]
    pub fn with_core_affinity(mut self, cores: Vec<usize>) -> Self {
        self.core_affinity = Some(cores);
        self
    }

    /// Set the default deadline.
    #[must_use]
    pub fn with_deadline(mut self, deadline: Duration) -> Self {
        self.default_deadline = Some(deadline);
        self
    }
}
