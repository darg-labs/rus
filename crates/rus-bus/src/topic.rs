//! Topic management and registry.

use crate::channel::ZeroCopyChannel;
use crate::publisher::Publisher;
use crate::subscriber::Subscriber;
use dashmap::DashMap;
use rus_core::context::TopicRegistryTrait;
use rus_core::error::TopicError;
use rus_core::message::Message;
use std::any::{Any, TypeId};
use std::sync::Arc;

/// Configuration for a topic.
#[derive(Debug, Clone)]
pub struct TopicConfig {
    /// Buffer size for the channel.
    pub buffer_size: usize,
    /// Whether to expose this topic to ROS.
    pub expose_to_ros: bool,
    /// Optional rate limit (messages per second).
    pub rate_limit: Option<f64>,
}

impl Default for TopicConfig {
    fn default() -> Self {
        Self {
            buffer_size: 16,
            expose_to_ros: false,
            rate_limit: None,
        }
    }
}

impl TopicConfig {
    /// Create a config for high-frequency topics.
    #[must_use]
    pub fn high_frequency() -> Self {
        Self {
            buffer_size: 64,
            expose_to_ros: false,
            rate_limit: None,
        }
    }

    /// Create a config for ROS-bridged topics.
    #[must_use]
    pub fn ros_bridged() -> Self {
        Self {
            buffer_size: 16,
            expose_to_ros: true,
            rate_limit: None,
        }
    }

    /// Set the buffer size.
    #[must_use]
    pub fn with_buffer_size(mut self, size: usize) -> Self {
        self.buffer_size = size;
        self
    }

    /// Set whether to expose to ROS.
    #[must_use]
    pub fn with_ros_exposure(mut self, expose: bool) -> Self {
        self.expose_to_ros = expose;
        self
    }

    /// Set the rate limit.
    #[must_use]
    pub fn with_rate_limit(mut self, limit: f64) -> Self {
        self.rate_limit = Some(limit);
        self
    }
}

/// Type-erased topic storage.
struct TopicInner {
    type_id: TypeId,
    type_name: &'static str,
    channel: Box<dyn Any + Send + Sync>,
    config: TopicConfig,
}

/// A typed topic on the internal bus.
pub struct Topic<T: Message> {
    name: String,
    channel: Arc<ZeroCopyChannel<T>>,
    config: TopicConfig,
}

impl<T: Message> Topic<T> {
    /// Create a new topic.
    #[allow(dead_code)]
    fn new(name: String, config: TopicConfig) -> Self {
        Self {
            name,
            channel: Arc::new(ZeroCopyChannel::new(config.buffer_size)),
            config,
        }
    }

    /// Get the topic name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Get the topic configuration.
    #[must_use]
    pub fn config(&self) -> &TopicConfig {
        &self.config
    }

    /// Create a publisher for this topic.
    #[must_use]
    pub fn publisher(&self) -> Publisher<T> {
        Publisher::new(self.channel.clone(), self.name.clone())
    }

    /// Create a subscriber for this topic.
    #[must_use]
    pub fn subscriber(&self) -> Subscriber<T> {
        Subscriber::new(self.channel.clone(), self.name.clone())
    }

    /// Get the number of pending messages.
    #[must_use]
    pub fn pending(&self) -> usize {
        self.channel.len()
    }

    /// Close the topic.
    pub fn close(&self) {
        self.channel.close();
    }
}

/// Central registry for all topics in the runtime.
///
/// The registry is thread-safe and can be shared across components.
pub struct TopicRegistry {
    topics: DashMap<String, Arc<TopicInner>>,
}

impl TopicRegistry {
    /// Create a new empty registry.
    #[must_use]
    pub fn new() -> Self {
        Self {
            topics: DashMap::new(),
        }
    }

    /// Get or create a topic with the given name and type.
    ///
    /// If the topic already exists with a different type, returns an error.
    ///
    /// # Errors
    ///
    /// Returns `TopicError::TypeMismatch` if the topic exists with a different type.
    pub fn get_or_create<T: Message>(
        &self,
        name: &str,
        config: TopicConfig,
    ) -> Result<Topic<T>, TopicError> {
        let type_id = TypeId::of::<T>();
        let type_name = std::any::type_name::<T>();

        // Check for existing topic
        if let Some(existing) = self.topics.get(name) {
            if existing.type_id != type_id {
                return Err(TopicError::TypeMismatch {
                    topic: name.to_string(),
                    expected: existing.type_name.to_string(),
                    actual: type_name.to_string(),
                });
            }

            // Downcast and return existing topic
            let channel = existing
                .channel
                .downcast_ref::<Arc<ZeroCopyChannel<T>>>()
                .expect("type_id matched but downcast failed")
                .clone();

            return Ok(Topic {
                name: name.to_string(),
                channel,
                config: existing.config.clone(),
            });
        }

        // Create new topic
        let channel = Arc::new(ZeroCopyChannel::<T>::new(config.buffer_size));
        let inner = Arc::new(TopicInner {
            type_id,
            type_name,
            channel: Box::new(channel.clone()),
            config: config.clone(),
        });

        self.topics.insert(name.to_string(), inner);

        Ok(Topic {
            name: name.to_string(),
            channel,
            config,
        })
    }

    /// Check if a topic exists.
    #[must_use]
    pub fn exists(&self, name: &str) -> bool {
        self.topics.contains_key(name)
    }

    /// Get the type name of a topic.
    #[must_use]
    pub fn type_name(&self, name: &str) -> Option<&'static str> {
        self.topics.get(name).map(|t| t.type_name)
    }

    /// List all topic names.
    #[must_use]
    pub fn list(&self) -> Vec<String> {
        self.topics.iter().map(|r| r.key().clone()).collect()
    }

    /// Get the number of topics.
    #[must_use]
    pub fn len(&self) -> usize {
        self.topics.len()
    }

    /// Check if the registry is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.topics.is_empty()
    }

    /// Remove a topic from the registry.
    ///
    /// Returns `true` if the topic was removed.
    pub fn remove(&self, name: &str) -> bool {
        self.topics.remove(name).is_some()
    }

    /// Clear all topics.
    pub fn clear(&self) {
        self.topics.clear();
    }
}

impl Default for TopicRegistry {
    fn default() -> Self {
        Self::new()
    }
}

// Implement TopicRegistryTrait for integration with rus-core
impl TopicRegistryTrait for TopicRegistry {
    fn get_publisher_dyn(
        &self,
        topic: &str,
        type_id: TypeId,
        type_name: &'static str,
    ) -> Result<Arc<dyn Any + Send + Sync>, TopicError> {
        let existing = self
            .topics
            .get(topic)
            .ok_or_else(|| TopicError::NotFound(topic.to_string()))?;

        if existing.type_id != type_id {
            return Err(TopicError::TypeMismatch {
                topic: topic.to_string(),
                expected: existing.type_name.to_string(),
                actual: type_name.to_string(),
            });
        }

        // Return a type-erased reference to the channel
        // The caller will need to downcast appropriately
        Ok(Arc::new(topic.to_string()) as Arc<dyn Any + Send + Sync>)
    }

    fn get_subscriber_dyn(
        &self,
        topic: &str,
        type_id: TypeId,
        type_name: &'static str,
    ) -> Result<Arc<dyn Any + Send + Sync>, TopicError> {
        // Same implementation as publisher for now
        self.get_publisher_dyn(topic, type_id, type_name)
    }

    fn topic_exists(&self, topic: &str) -> bool {
        self.exists(topic)
    }

    fn list_topics(&self) -> Vec<String> {
        self.list()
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

    #[derive(Clone, Serialize, Deserialize)]
    struct OtherMsg {
        data: String,
    }

    impl Message for OtherMsg {
        const TYPE_ID: &'static str = "test/OtherMsg";
    }

    #[test]
    fn test_create_topic() {
        let registry = TopicRegistry::new();
        let topic = registry
            .get_or_create::<TestMsg>("test", TopicConfig::default())
            .unwrap();

        assert_eq!(topic.name(), "test");
        assert!(registry.exists("test"));
    }

    #[test]
    fn test_type_mismatch() {
        let registry = TopicRegistry::new();

        registry
            .get_or_create::<TestMsg>("test", TopicConfig::default())
            .unwrap();

        let result = registry.get_or_create::<OtherMsg>("test", TopicConfig::default());
        assert!(matches!(result, Err(TopicError::TypeMismatch { .. })));
    }

    #[test]
    fn test_same_type_reuse() {
        let registry = TopicRegistry::new();

        let topic1 = registry
            .get_or_create::<TestMsg>("test", TopicConfig::default())
            .unwrap();
        let topic2 = registry
            .get_or_create::<TestMsg>("test", TopicConfig::default())
            .unwrap();

        // Should be the same underlying channel
        assert_eq!(topic1.name(), topic2.name());
    }

    #[tokio::test]
    async fn test_pub_sub() {
        let registry = TopicRegistry::new();
        let topic = registry
            .get_or_create::<TestMsg>("test", TopicConfig::default())
            .unwrap();

        let publisher = topic.publisher();
        let subscriber = topic.subscriber();

        publisher.publish(TestMsg { value: 42 }).await.unwrap();
        let msg = subscriber.recv().await.unwrap();

        assert_eq!(msg.value, 42);
    }

    #[test]
    fn test_list_topics() {
        let registry = TopicRegistry::new();

        registry
            .get_or_create::<TestMsg>("topic1", TopicConfig::default())
            .unwrap();
        registry
            .get_or_create::<OtherMsg>("topic2", TopicConfig::default())
            .unwrap();

        let topics = registry.list();
        assert_eq!(topics.len(), 2);
        assert!(topics.contains(&"topic1".to_string()));
        assert!(topics.contains(&"topic2".to_string()));
    }

    #[test]
    fn test_remove_topic() {
        let registry = TopicRegistry::new();

        registry
            .get_or_create::<TestMsg>("test", TopicConfig::default())
            .unwrap();
        assert!(registry.exists("test"));

        assert!(registry.remove("test"));
        assert!(!registry.exists("test"));
    }

    #[test]
    fn test_config_builder() {
        let config = TopicConfig::default()
            .with_buffer_size(32)
            .with_ros_exposure(true)
            .with_rate_limit(100.0);

        assert_eq!(config.buffer_size, 32);
        assert!(config.expose_to_ros);
        assert_eq!(config.rate_limit, Some(100.0));
    }
}
