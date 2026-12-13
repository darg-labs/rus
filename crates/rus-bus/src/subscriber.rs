//! Subscriber handle for receiving messages from a topic.

use crate::channel::ZeroCopyChannel;
use rus_core::message::Message;
use std::sync::Arc;

/// Subscriber handle for receiving messages from a topic.
///
/// Subscribers are cheap to clone and can be shared across tasks.
/// Each received message is an `Arc<T>` for zero-copy access.
pub struct Subscriber<T: Message> {
    channel: Arc<ZeroCopyChannel<T>>,
    topic_name: String,
}

impl<T: Message> Subscriber<T> {
    /// Create a new subscriber for a channel.
    pub(crate) fn new(channel: Arc<ZeroCopyChannel<T>>, topic_name: String) -> Self {
        Self {
            channel,
            topic_name,
        }
    }

    /// Get the topic name.
    #[must_use]
    pub fn topic(&self) -> &str {
        &self.topic_name
    }

    /// Receive a message, waiting if none are available.
    ///
    /// Returns `None` if the channel is closed and empty.
    pub async fn recv(&self) -> Option<Arc<T>> {
        self.channel.recv().await
    }

    /// Try to receive a message without waiting.
    ///
    /// Returns `None` if no message is available.
    #[must_use]
    pub fn try_recv(&self) -> Option<Arc<T>> {
        self.channel.try_recv()
    }

    /// Check if there are pending messages.
    #[must_use]
    pub fn has_pending(&self) -> bool {
        !self.channel.is_empty()
    }

    /// Get the number of pending messages.
    #[must_use]
    pub fn pending(&self) -> usize {
        self.channel.len()
    }

    /// Check if the channel is closed.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.channel.is_closed()
    }

    /// Drain all pending messages into a vector.
    #[must_use]
    pub fn drain(&self) -> Vec<Arc<T>> {
        let mut messages = Vec::new();
        while let Some(msg) = self.try_recv() {
            messages.push(msg);
        }
        messages
    }
}

impl<T: Message> Clone for Subscriber<T> {
    fn clone(&self) -> Self {
        Self {
            channel: self.channel.clone(),
            topic_name: self.topic_name.clone(),
        }
    }
}

impl<T: Message> std::fmt::Debug for Subscriber<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Subscriber")
            .field("topic", &self.topic_name)
            .field("pending", &self.pending())
            .field("closed", &self.is_closed())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::{Deserialize, Serialize};

    #[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
    struct TestMsg {
        value: i32,
    }

    impl Message for TestMsg {
        const TYPE_ID: &'static str = "test/TestMsg";
    }

    #[tokio::test]
    async fn test_recv() {
        let channel = Arc::new(ZeroCopyChannel::new(16));
        let subscriber = Subscriber::new(channel.clone(), "test".to_string());

        channel.send(Arc::new(TestMsg { value: 42 })).await.unwrap();

        let msg = subscriber.recv().await.unwrap();
        assert_eq!(msg.value, 42);
    }

    #[test]
    fn test_try_recv_empty() {
        let channel = Arc::new(ZeroCopyChannel::<TestMsg>::new(16));
        let subscriber = Subscriber::new(channel, "test".to_string());

        assert!(subscriber.try_recv().is_none());
        assert!(!subscriber.has_pending());
    }

    #[tokio::test]
    async fn test_drain() {
        let channel = Arc::new(ZeroCopyChannel::new(16));
        let subscriber = Subscriber::new(channel.clone(), "test".to_string());

        for i in 0..5 {
            channel.send(Arc::new(TestMsg { value: i })).await.unwrap();
        }

        let messages = subscriber.drain();
        assert_eq!(messages.len(), 5);
        assert!(!subscriber.has_pending());
    }

    #[tokio::test]
    async fn test_closed_channel() {
        let channel = Arc::new(ZeroCopyChannel::<TestMsg>::new(16));
        let subscriber = Subscriber::new(channel.clone(), "test".to_string());

        channel.close();

        assert!(subscriber.is_closed());
        assert!(subscriber.recv().await.is_none());
    }
}
