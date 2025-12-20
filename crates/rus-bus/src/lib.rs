//! Zero-copy internal message bus for the RUS runtime.
//!
//! This crate provides the internal communication infrastructure:
//! - [`Topic<T>`] - Typed topics for message passing
//! - [`Publisher<T>`] - Send messages to a topic
//! - [`Subscriber<T>`] - Receive messages from a topic
//! - [`TopicRegistry`] - Central registry for all topics
//!
//! # Zero-Copy Design
//!
//! Messages are wrapped in `Arc<T>` to avoid copying when multiple
//! subscribers need the same message. The channel implementation
//! uses bounded buffers with backpressure to prevent memory exhaustion.
//!
//! # Example
//!
//! ```ignore
//! use rus_bus::{TopicRegistry, TopicConfig};
//! use rus_core::Message;
//!
//! #[derive(Clone, serde::Serialize, serde::Deserialize)]
//! struct Velocity { x: f64, y: f64 }
//!
//! impl Message for Velocity {
//!     const TYPE_ID: &'static str = "Velocity";
//! }
//!
//! let registry = TopicRegistry::new();
//! let topic = registry.get_or_create::<Velocity>("cmd_vel", TopicConfig::default())?;
//!
//! let publisher = topic.publisher();
//! let subscriber = topic.subscriber();
//!
//! publisher.publish(Velocity { x: 1.0, y: 0.0 }).await?;
//! let msg = subscriber.recv().await;
//! ```

pub mod channel;
pub mod publisher;
pub mod subscriber;
pub mod topic;

pub use publisher::Publisher;
pub use subscriber::Subscriber;
pub use topic::{Topic, TopicConfig, TopicRegistry};
