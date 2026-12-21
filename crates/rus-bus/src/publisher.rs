//! Publisher handle for sending messages to a topic.

use crate::channel::ZeroCopyChannel;
use rus_core::error::TopicError;
use rus_core::message::Message;
use std::sync::Arc;

/// Publisher handle for sending messages to a topic.
///
/// Publishers are cheap to clone and can be shared across tasks.
/// Each publish operation is zero-copy when using `publish_arc`.
pub struct Publisher<T: Message> {
    channel: Arc<ZeroCopyChannel<T>>,
    topic_name: String,
}

impl<T: Message> Publisher<T> {
    /// Create a new publisher for a channel.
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

    /// Publish a message, waiting if the channel is full.
    ///
    /// The message is wrapped in an Arc for zero-copy multi-subscriber delivery.
    ///
    /// # Errors
    ///
    /// Returns an error if the channel is closed.
    pub async fn publish(&self, msg: T) -> Result<(), TopicError> {
        self.publish_arc(Arc::new(msg)).await
    }

    /// Publish an Arc-wrapped message directly.
    ///
    /// Use this when you already have an Arc to avoid an extra allocation.
    ///
    /// # Errors
    ///
    /// Returns an error if the channel is closed.
    pub async fn publish_arc(&self, msg: Arc<T>) -> Result<(), TopicError> {
        self.channel
            .send(msg)
            .await
            .map_err(|_| TopicError::ChannelClosed)
    }

    /// Try to publish a message without waiting.
    ///
    /// # Errors
    ///
    /// Returns an error if the channel is full or closed.
    pub fn try_publish(&self, msg: T) -> Result<(), TopicError> {
        self.try_publish_arc(Arc::new(msg))
    }

    /// Try to publish an Arc-wrapped message without waiting.
    ///
    /// # Errors
    ///
    /// Returns an error if the channel is full or closed.
    pub fn try_publish_arc(&self, msg: Arc<T>) -> Result<(), TopicError> {
        self.channel.try_send(msg).map_err(|_| {
            if self.channel.is_closed() {
                TopicError::ChannelClosed
            } else {
                TopicError::Backpressure
            }
        })
    }

    /// Check if the channel is closed.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.channel.is_closed()
    }

    /// Get the number of pending messages in the channel.
    #[must_use]
    pub fn pending(&self) -> usize {
        self.channel.len()
    }
}

impl<T: Message> Clone for Publisher<T> {
    fn clone(&self) -> Self {
        Self {
            channel: self.channel.clone(),
            topic_name: self.topic_name.clone(),
        }
    }
}

impl<T: Message> std::fmt::Debug for Publisher<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Publisher")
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
    async fn test_publish() {
        let channel = Arc::new(ZeroCopyChannel::new(16));
        let publisher = Publisher::new(channel.clone(), "test".to_string());

        publisher.publish(TestMsg { value: 42 }).await.unwrap();

        let msg = channel.try_recv().unwrap();
        assert_eq!(msg.value, 42);
    }

    #[tokio::test]
    async fn test_try_publish_backpressure() {
        let channel = Arc::new(ZeroCopyChannel::new(1));
        let publisher = Publisher::new(channel, "test".to_string());

        publisher.try_publish(TestMsg { value: 1 }).unwrap();
        let result = publisher.try_publish(TestMsg { value: 2 });

        assert!(matches!(result, Err(TopicError::Backpressure)));
    }

    #[test]
    fn test_clone() {
        let channel = Arc::new(ZeroCopyChannel::<TestMsg>::new(16));
        let publisher = Publisher::new(channel, "test".to_string());
        let cloned = publisher.clone();

        assert_eq!(publisher.topic(), cloned.topic());
    }
}
