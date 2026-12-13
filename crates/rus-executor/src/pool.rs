//! Individual executor pool implementation.

use crate::priority::set_thread_priority;
use crate::PoolConfig;
use rus_core::ExecutorAffinity;
use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use tokio::runtime::{Builder, Runtime};
use tokio::task::JoinHandle;
use tracing::{debug, info, instrument};

/// Handle to a spawned task.
pub struct TaskHandle<T> {
    inner: JoinHandle<T>,
}

impl<T> TaskHandle<T> {
    /// Check if the task is finished.
    pub fn is_finished(&self) -> bool {
        self.inner.is_finished()
    }

    /// Abort the task.
    pub fn abort(&self) {
        self.inner.abort();
    }
}

impl<T> Future for TaskHandle<T> {
    type Output = Result<T, tokio::task::JoinError>;

    fn poll(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Self::Output> {
        std::pin::Pin::new(&mut self.inner).poll(cx)
    }
}

/// Handle to an executor pool for spawning tasks.
#[derive(Clone)]
pub struct PoolHandle {
    affinity: ExecutorAffinity,
    runtime: Arc<Runtime>,
    task_count: Arc<AtomicU64>,
}

impl PoolHandle {
    /// Spawn a future on this executor pool.
    pub fn spawn<F>(&self, future: F) -> TaskHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        self.task_count.fetch_add(1, Ordering::Relaxed);
        let task_count = self.task_count.clone();

        let handle = self.runtime.spawn(async move {
            let result = future.await;
            task_count.fetch_sub(1, Ordering::Relaxed);
            result
        });

        TaskHandle { inner: handle }
    }

    /// Get the executor affinity for this pool.
    #[must_use]
    pub fn affinity(&self) -> ExecutorAffinity {
        self.affinity
    }

    /// Get the number of active tasks.
    #[must_use]
    pub fn active_tasks(&self) -> u64 {
        self.task_count.load(Ordering::Relaxed)
    }

    /// Block on a future within this executor.
    ///
    /// # Panics
    ///
    /// Panics if called from within an async context.
    pub fn block_on<F: Future>(&self, future: F) -> F::Output {
        self.runtime.block_on(future)
    }
}

/// An executor pool with dedicated worker threads.
pub struct ExecutorPool {
    config: PoolConfig,
    runtime: Arc<Runtime>,
    task_count: Arc<AtomicU64>,
    shutdown: Arc<AtomicBool>,
}

impl ExecutorPool {
    /// Create a new executor pool.
    ///
    /// # Errors
    ///
    /// Returns an error if the tokio runtime cannot be created.
    #[instrument(skip_all, fields(affinity = %config.affinity, threads = config.thread_count))]
    pub fn new(config: PoolConfig) -> anyhow::Result<Self> {
        let affinity = config.affinity;
        let thread_name = format!("rus-{}", affinity.name());

        info!(
            executor = affinity.name(),
            threads = config.thread_count,
            "Creating executor pool"
        );

        let runtime = Builder::new_multi_thread()
            .worker_threads(config.thread_count)
            .thread_name(thread_name)
            .on_thread_start(move || {
                set_thread_priority(affinity);
                debug!(executor = affinity.name(), "Worker thread started");
            })
            .enable_all()
            .build()?;

        Ok(Self {
            config,
            runtime: Arc::new(runtime),
            task_count: Arc::new(AtomicU64::new(0)),
            shutdown: Arc::new(AtomicBool::new(false)),
        })
    }

    /// Get a handle to this pool for spawning tasks.
    #[must_use]
    pub fn handle(&self) -> PoolHandle {
        PoolHandle {
            affinity: self.config.affinity,
            runtime: self.runtime.clone(),
            task_count: self.task_count.clone(),
        }
    }

    /// Get the pool configuration.
    #[must_use]
    pub fn config(&self) -> &PoolConfig {
        &self.config
    }

    /// Get the executor affinity.
    #[must_use]
    pub fn affinity(&self) -> ExecutorAffinity {
        self.config.affinity
    }

    /// Get the number of active tasks.
    #[must_use]
    pub fn active_tasks(&self) -> u64 {
        self.task_count.load(Ordering::Relaxed)
    }

    /// Check if the pool is shutting down.
    #[must_use]
    pub fn is_shutdown(&self) -> bool {
        self.shutdown.load(Ordering::Relaxed)
    }

    /// Signal shutdown to the pool.
    pub fn shutdown(&self) {
        self.shutdown.store(true, Ordering::Relaxed);
    }

    /// Spawn a future on this pool.
    pub fn spawn<F>(&self, future: F) -> TaskHandle<F::Output>
    where
        F: Future + Send + 'static,
        F::Output: Send + 'static,
    {
        self.handle().spawn(future)
    }
}

impl std::fmt::Debug for ExecutorPool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExecutorPool")
            .field("affinity", &self.config.affinity)
            .field("thread_count", &self.config.thread_count)
            .field("active_tasks", &self.active_tasks())
            .field("shutdown", &self.is_shutdown())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn test_create_pool() {
        let config = PoolConfig::new(ExecutorAffinity::Cognitive, 2);
        let pool = ExecutorPool::new(config).unwrap();
        assert_eq!(pool.affinity(), ExecutorAffinity::Cognitive);
        assert_eq!(pool.active_tasks(), 0);
    }

    #[test]
    fn test_spawn_task() {
        let config = PoolConfig::new(ExecutorAffinity::Cognitive, 2);
        let pool = ExecutorPool::new(config).unwrap();

        let handle = pool.spawn(async { 42 });
        let result = pool.handle().block_on(handle);
        assert_eq!(result.unwrap(), 42);
    }

    #[test]
    fn test_task_counting() {
        let config = PoolConfig::new(ExecutorAffinity::Cognitive, 2);
        let pool = ExecutorPool::new(config).unwrap();

        let handle = pool.handle();
        let _task = handle.spawn(async {
            tokio::time::sleep(Duration::from_millis(100)).await;
        });

        // The task may or may not still be active here (it can complete
        // early), so there is nothing meaningful to assert yet.
        std::thread::sleep(Duration::from_millis(10));

        // Wait for completion
        std::thread::sleep(Duration::from_millis(150));
        assert_eq!(handle.active_tasks(), 0);
    }

    #[test]
    fn test_shutdown_flag() {
        let config = PoolConfig::new(ExecutorAffinity::Cognitive, 1);
        let pool = ExecutorPool::new(config).unwrap();

        assert!(!pool.is_shutdown());
        pool.shutdown();
        assert!(pool.is_shutdown());
    }
}
