//! Executor set managing all executor pools.

use crate::pool::{ExecutorPool, PoolHandle, TaskHandle};
use crate::PoolConfig;
use anyhow::Result;
use rus_config::ExecutorsConfig;
use rus_core::ExecutorAffinity;
use std::collections::HashMap;
use std::future::Future;
use std::time::Duration;
use tracing::info;

/// A set of executor pools for different priority levels.
///
/// The `ExecutorSet` manages all five executor pools and provides
/// a unified interface for spawning tasks based on their affinity.
pub struct ExecutorSet {
    pools: HashMap<ExecutorAffinity, ExecutorPool>,
}

impl ExecutorSet {
    /// Create a new executor set from configuration.
    ///
    /// # Errors
    ///
    /// Returns an error if any executor pool fails to initialize.
    pub fn new(config: &ExecutorsConfig) -> Result<Self> {
        info!("Initializing executor pools");

        let mut pools = HashMap::new();

        // Control executor - real-time priority
        let control_config = PoolConfig::new(ExecutorAffinity::Control, config.control_threads)
            .with_deadline(Duration::from_micros(config.control_deadline_us));
        pools.insert(
            ExecutorAffinity::Control,
            ExecutorPool::new(control_config)?,
        );

        // Perception executor - elevated priority
        let perception_config =
            PoolConfig::new(ExecutorAffinity::Perception, config.perception_threads)
                .with_deadline(Duration::from_micros(config.perception_deadline_us));
        pools.insert(
            ExecutorAffinity::Perception,
            ExecutorPool::new(perception_config)?,
        );

        // Cognitive executor - normal priority
        let cognitive_config =
            PoolConfig::new(ExecutorAffinity::Cognitive, config.cognitive_threads);
        pools.insert(
            ExecutorAffinity::Cognitive,
            ExecutorPool::new(cognitive_config)?,
        );

        // Learning executor - low priority
        let learning_config = PoolConfig::new(ExecutorAffinity::Learning, config.learning_threads);
        pools.insert(
            ExecutorAffinity::Learning,
            ExecutorPool::new(learning_config)?,
        );

        // ROS Bridge executor - low priority, fixed threads
        let ros_bridge_config = PoolConfig::new(ExecutorAffinity::RosBridge, 2);
        pools.insert(
            ExecutorAffinity::RosBridge,
            ExecutorPool::new(ros_bridge_config)?,
        );

        info!(
            control = config.control_threads,
            perception = config.perception_threads,
            cognitive = config.cognitive_threads,
            learning = config.learning_threads,
            ros_bridge = 2,
            "All executor pools initialized"
        );

        Ok(Self { pools })
    }

    /// Get a handle to a specific executor pool.
    ///
    /// # Panics
    ///
    /// Panics if the affinity is not found (should never happen).
    #[must_use]
    pub fn handle(&self, affinity: ExecutorAffinity) -> PoolHandle {
        self.pools
            .get(&affinity)
            .expect("all affinities should have pools")
            .handle()
    }

    /// Get a reference to a specific executor pool.
    #[must_use]
    pub fn pool(&self, affinity: ExecutorAffinity) -> Option<&ExecutorPool> {
        self.pools.get(&affinity)
    }

    /// Spawn a future on the appropriate executor based on affinity.
    pub fn spawn<F>(&self, affinity: ExecutorAffinity, future: F) -> TaskHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        self.handle(affinity).spawn(future)
    }

    /// Spawn a future on the default (Cognitive) executor.
    pub fn spawn_default<F>(&self, future: F) -> TaskHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        self.spawn(ExecutorAffinity::default(), future)
    }

    /// Get statistics for all executor pools.
    #[must_use]
    pub fn stats(&self) -> ExecutorStats {
        let mut pool_stats = HashMap::new();

        for (affinity, pool) in &self.pools {
            pool_stats.insert(
                *affinity,
                PoolStats {
                    active_tasks: pool.active_tasks(),
                    thread_count: pool.config().thread_count,
                    is_shutdown: pool.is_shutdown(),
                },
            );
        }

        ExecutorStats { pools: pool_stats }
    }

    /// Signal shutdown to all executor pools.
    pub fn shutdown_all(&self) {
        info!("Shutting down all executor pools");
        for pool in self.pools.values() {
            pool.shutdown();
        }
    }

    /// Check if all pools are idle (no active tasks).
    #[must_use]
    pub fn is_idle(&self) -> bool {
        self.pools.values().all(|p| p.active_tasks() == 0)
    }
}

/// Statistics for a single executor pool.
#[derive(Debug, Clone)]
pub struct PoolStats {
    /// Number of currently active tasks.
    pub active_tasks: u64,
    /// Number of worker threads.
    pub thread_count: usize,
    /// Whether the pool is shutting down.
    pub is_shutdown: bool,
}

/// Statistics for all executor pools.
#[derive(Debug, Clone)]
pub struct ExecutorStats {
    /// Per-pool statistics.
    pub pools: HashMap<ExecutorAffinity, PoolStats>,
}

impl ExecutorStats {
    /// Get total active tasks across all pools.
    #[must_use]
    pub fn total_active_tasks(&self) -> u64 {
        self.pools.values().map(|s| s.active_tasks).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_create_executor_set() {
        let config = ExecutorsConfig::default();
        let set = ExecutorSet::new(&config).unwrap();

        // All pools should exist
        assert!(set.pool(ExecutorAffinity::Control).is_some());
        assert!(set.pool(ExecutorAffinity::Perception).is_some());
        assert!(set.pool(ExecutorAffinity::Cognitive).is_some());
        assert!(set.pool(ExecutorAffinity::Learning).is_some());
        assert!(set.pool(ExecutorAffinity::RosBridge).is_some());
    }

    #[test]
    fn test_spawn_on_affinity() {
        let config = ExecutorsConfig::default();
        let set = ExecutorSet::new(&config).unwrap();

        let handle = set.spawn(ExecutorAffinity::Cognitive, async { 42 });
        let result = set.handle(ExecutorAffinity::Cognitive).block_on(handle);
        assert_eq!(result.unwrap(), 42);
    }

    #[test]
    fn test_stats() {
        let config = ExecutorsConfig::default();
        let set = ExecutorSet::new(&config).unwrap();

        let stats = set.stats();
        assert_eq!(stats.pools.len(), 5);
        assert_eq!(stats.total_active_tasks(), 0);
    }

    #[test]
    fn test_shutdown() {
        let config = ExecutorsConfig::default();
        let set = ExecutorSet::new(&config).unwrap();

        set.shutdown_all();

        for pool in set.pools.values() {
            assert!(pool.is_shutdown());
        }
    }
}
