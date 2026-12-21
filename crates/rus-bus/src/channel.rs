//! Zero-copy channel implementation using Arc for message sharing.

use parking_lot::Mutex;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::sync::Notify;

/// A zero-copy channel that shares messages via `Arc<T>`.
///
/// This channel is optimized for the internal bus where:
/// - Multiple subscribers may need the same message
/// - Backpressure is preferred over message loss
/// - Low latency is critical for control loops
pub struct ZeroCopyChannel<T> {
    buffer: Mutex<VecDeque<Arc<T>>>,
    capacity: usize,
    len: AtomicUsize,
    closed: AtomicBool,
    notify_recv: Arc<Notify>,
    notify_send: Arc<Notify>,
}

impl<T: Send + Sync + 'static> ZeroCopyChannel<T> {
    /// Create a new channel with the specified capacity.
    #[must_use]
    pub fn new(capacity: usize) -> Self {
        Self {
            buffer: Mutex::new(VecDeque::with_capacity(capacity)),
            capacity,
            len: AtomicUsize::new(0),
            closed: AtomicBool::new(false),
            notify_recv: Arc::new(Notify::new()),
            notify_send: Arc::new(Notify::new()),
        }
    }

    /// Try to send a message without blocking.
    ///
    /// Returns `Err(msg)` if the channel is full or closed.
    pub fn try_send(&self, msg: Arc<T>) -> Result<(), Arc<T>> {
        if self.closed.load(Ordering::Acquire) {
            return Err(msg);
        }

        let mut buffer = self.buffer.lock();
        if buffer.len() >= self.capacity {
            return Err(msg);
        }

        buffer.push_back(msg);
        self.len.store(buffer.len(), Ordering::Release);
        drop(buffer);

        self.notify_recv.notify_one();
        Ok(())
    }

    /// Send a message, waiting if the buffer is full.
    ///
    /// Returns `Err(msg)` if the channel is closed.
    pub async fn send(&self, msg: Arc<T>) -> Result<(), Arc<T>> {
        loop {
            if self.closed.load(Ordering::Acquire) {
                return Err(msg);
            }

            {
                let mut buffer = self.buffer.lock();
                if buffer.len() < self.capacity {
                    buffer.push_back(msg);
                    self.len.store(buffer.len(), Ordering::Release);
                    drop(buffer);
                    self.notify_recv.notify_one();
                    return Ok(());
                }
            }

            self.notify_send.notified().await;
        }
    }

    /// Try to receive a message without blocking.
    ///
    /// Returns `None` if the channel is empty.
    #[must_use]
    pub fn try_recv(&self) -> Option<Arc<T>> {
        let mut buffer = self.buffer.lock();
        let msg = buffer.pop_front();
        if msg.is_some() {
            self.len.store(buffer.len(), Ordering::Release);
            drop(buffer);
            self.notify_send.notify_one();
        }
        msg
    }

    /// Receive a message, waiting if the buffer is empty.
    ///
    /// Returns `None` if the channel is closed and empty.
    pub async fn recv(&self) -> Option<Arc<T>> {
        loop {
            {
                let mut buffer = self.buffer.lock();
                if let Some(msg) = buffer.pop_front() {
                    self.len.store(buffer.len(), Ordering::Release);
                    drop(buffer);
                    self.notify_send.notify_one();
                    return Some(msg);
                }

                if self.closed.load(Ordering::Acquire) {
                    return None;
                }
            }

            self.notify_recv.notified().await;
        }
    }

    /// Get the current number of messages in the buffer.
    #[must_use]
    pub fn len(&self) -> usize {
        self.len.load(Ordering::Acquire)
    }

    /// Check if the buffer is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Get the channel capacity.
    #[must_use]
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Check if the channel is closed.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Acquire)
    }

    /// Close the channel.
    ///
    /// After closing, sends will fail and receives will drain remaining messages.
    pub fn close(&self) {
        self.closed.store(true, Ordering::Release);
        self.notify_recv.notify_waiters();
        self.notify_send.notify_waiters();
    }
}

impl<T> Drop for ZeroCopyChannel<T> {
    fn drop(&mut self) {
        // Inline close logic to avoid trait bound requirements
        self.closed.store(true, Ordering::Release);
        self.notify_recv.notify_waiters();
        self.notify_send.notify_waiters();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_send_recv() {
        let channel = ZeroCopyChannel::<String>::new(16);
        let msg = Arc::new("hello".to_string());

        channel.send(msg.clone()).await.unwrap();
        let received = channel.recv().await.unwrap();

        // Same Arc, no copy
        assert!(Arc::ptr_eq(&msg, &received));
    }

    #[tokio::test]
    async fn test_try_send_recv() {
        let channel = ZeroCopyChannel::<i32>::new(2);

        assert!(channel.try_send(Arc::new(1)).is_ok());
        assert!(channel.try_send(Arc::new(2)).is_ok());

        assert_eq!(*channel.try_recv().unwrap(), 1);
        assert_eq!(*channel.try_recv().unwrap(), 2);
        assert!(channel.try_recv().is_none());
    }

    #[tokio::test]
    async fn test_backpressure() {
        let channel = ZeroCopyChannel::<u32>::new(2);

        channel.try_send(Arc::new(1)).unwrap();
        channel.try_send(Arc::new(2)).unwrap();

        // Third should fail - channel full
        assert!(channel.try_send(Arc::new(3)).is_err());
        assert_eq!(channel.len(), 2);
    }

    #[tokio::test]
    async fn test_close() {
        let channel = ZeroCopyChannel::<i32>::new(16);

        channel.send(Arc::new(1)).await.unwrap();
        channel.close();

        // Can still receive buffered messages
        assert!(channel.recv().await.is_some());

        // But new sends fail
        assert!(channel.send(Arc::new(2)).await.is_err());

        // And recv returns None when empty
        assert!(channel.recv().await.is_none());
    }

    #[tokio::test]
    async fn test_concurrent_send_recv() {
        let channel = Arc::new(ZeroCopyChannel::<i32>::new(100));
        let channel_clone = channel.clone();

        let sender = tokio::spawn(async move {
            for i in 0..50 {
                channel_clone.send(Arc::new(i)).await.unwrap();
            }
        });

        let receiver = tokio::spawn(async move {
            let mut received = Vec::new();
            for _ in 0..50 {
                if let Some(msg) = channel.recv().await {
                    received.push(*msg);
                }
            }
            received
        });

        sender.await.unwrap();
        let received = receiver.await.unwrap();

        assert_eq!(received.len(), 50);
    }
}
