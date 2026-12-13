//! Component context providing access to runtime services.

use crate::error::TopicError;
use crate::message::Message;
use std::any::{Any, TypeId};
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

/// Trait for topic registry to avoid circular dependencies.
///
/// This trait is implemented by the actual TopicRegistry in rus-bus,
/// allowing rus-core to define ComponentContext without depending on rus-bus.
pub trait TopicRegistryTrait: Send + Sync {
    /// Get a type-erased publisher for a topic.
    fn get_publisher_dyn(
        &self,
        topic: &str,
        type_id: TypeId,
        type_name: &'static str,
    ) -> Result<Arc<dyn Any + Send + Sync>, TopicError>;

    /// Get a type-erased subscriber for a topic.
    fn get_subscriber_dyn(
        &self,
        topic: &str,
        type_id: TypeId,
        type_name: &'static str,
    ) -> Result<Arc<dyn Any + Send + Sync>, TopicError>;

    /// Check if a topic exists.
    fn topic_exists(&self, topic: &str) -> bool;

    /// List all topic names.
    fn list_topics(&self) -> Vec<String>;
}

/// Provides access to runtime services within a component.
///
/// Each component receives a mutable reference to its context during
/// lifecycle callbacks and execution. The context provides:
/// - Topic publishers and subscribers
/// - Cancellation tokens for graceful shutdown
/// - Logging helpers
///
/// # Example
///
/// ```ignore
/// async fn execute(&mut self, ctx: &mut ComponentContext) -> Result<(), ComponentError> {
///     // Check for cancellation
///     if ctx.is_cancelled() {
///         return Ok(());
///     }
///
///     // Log an event
///     ctx.log_event("Processing sensor data");
///
///     Ok(())
/// }
/// ```
pub struct ComponentContext {
    component_name: String,
    cancel_token: CancellationToken,
    topic_registry: Option<Arc<dyn TopicRegistryTrait>>,
}

impl ComponentContext {
    /// Create a new component context.
    #[must_use]
    pub fn new(component_name: String, cancel_token: CancellationToken) -> Self {
        Self {
            component_name,
            cancel_token,
            topic_registry: None,
        }
    }

    /// Create a context with a topic registry.
    #[must_use]
    pub fn with_registry(
        component_name: String,
        cancel_token: CancellationToken,
        topic_registry: Arc<dyn TopicRegistryTrait>,
    ) -> Self {
        Self {
            component_name,
            cancel_token,
            topic_registry: Some(topic_registry),
        }
    }

    /// Get the component name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.component_name
    }

    /// Get the cancellation token for this component.
    #[must_use]
    pub fn cancel_token(&self) -> &CancellationToken {
        &self.cancel_token
    }

    /// Check if cancellation has been requested.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.cancel_token.is_cancelled()
    }

    /// Request cancellation of this component.
    pub fn cancel(&self) {
        self.cancel_token.cancel();
    }

    /// Create a child cancellation token.
    ///
    /// The child token is cancelled when either the parent is cancelled
    /// or the child is explicitly cancelled.
    #[must_use]
    pub fn child_token(&self) -> CancellationToken {
        self.cancel_token.child_token()
    }

    /// Log a structured event.
    ///
    /// Events are logged with the component name for easy filtering.
    pub fn log_event(&self, message: &str) {
        tracing::info!(component = %self.component_name, "{}", message);
    }

    /// Log a debug message.
    pub fn log_debug(&self, message: &str) {
        tracing::debug!(component = %self.component_name, "{}", message);
    }

    /// Log a warning.
    pub fn log_warn(&self, message: &str) {
        tracing::warn!(component = %self.component_name, "{}", message);
    }

    /// Log an error.
    pub fn log_error(&self, message: &str) {
        tracing::error!(component = %self.component_name, "{}", message);
    }

    /// Check if topics are available (registry is set).
    #[must_use]
    pub fn has_topics(&self) -> bool {
        self.topic_registry.is_some()
    }

    /// Get the topic registry, if available.
    #[must_use]
    pub fn topic_registry(&self) -> Option<&Arc<dyn TopicRegistryTrait>> {
        self.topic_registry.as_ref()
    }

    /// Get a publisher for a typed topic.
    ///
    /// # Errors
    ///
    /// Returns an error if:
    /// - No topic registry is available
    /// - The topic doesn't exist
    /// - Type mismatch with existing topic
    pub fn publisher<T: Message>(
        &self,
        topic: &str,
    ) -> Result<Arc<dyn Any + Send + Sync>, TopicError> {
        let registry = self
            .topic_registry
            .as_ref()
            .ok_or_else(|| TopicError::NotFound("no topic registry available".to_string()))?;

        registry.get_publisher_dyn(topic, TypeId::of::<T>(), std::any::type_name::<T>())
    }

    /// Get a subscriber for a typed topic.
    ///
    /// # Errors
    ///
    /// Returns an error if:
    /// - No topic registry is available
    /// - The topic doesn't exist
    /// - Type mismatch with existing topic
    pub fn subscriber<T: Message>(
        &self,
        topic: &str,
    ) -> Result<Arc<dyn Any + Send + Sync>, TopicError> {
        let registry = self
            .topic_registry
            .as_ref()
            .ok_or_else(|| TopicError::NotFound("no topic registry available".to_string()))?;

        registry.get_subscriber_dyn(topic, TypeId::of::<T>(), std::any::type_name::<T>())
    }
}

impl std::fmt::Debug for ComponentContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ComponentContext")
            .field("component_name", &self.component_name)
            .field("is_cancelled", &self.is_cancelled())
            .field("has_topics", &self.has_topics())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_context_creation() {
        let token = CancellationToken::new();
        let ctx = ComponentContext::new("test_component".to_string(), token);

        assert_eq!(ctx.name(), "test_component");
        assert!(!ctx.is_cancelled());
        assert!(!ctx.has_topics());
    }

    #[test]
    fn test_cancellation() {
        let token = CancellationToken::new();
        let ctx = ComponentContext::new("test".to_string(), token);

        assert!(!ctx.is_cancelled());
        ctx.cancel();
        assert!(ctx.is_cancelled());
    }

    #[test]
    fn test_child_token() {
        let token = CancellationToken::new();
        let ctx = ComponentContext::new("test".to_string(), token);
        let child = ctx.child_token();

        assert!(!child.is_cancelled());
        ctx.cancel();
        assert!(child.is_cancelled());
    }

    #[test]
    fn test_debug_impl() {
        let token = CancellationToken::new();
        let ctx = ComponentContext::new("test".to_string(), token);
        let debug_str = format!("{:?}", ctx);

        assert!(debug_str.contains("test"));
        assert!(debug_str.contains("is_cancelled"));
    }
}
