//! Core types, traits, and errors for the RUS runtime.
//!
//! This crate provides the foundational abstractions that all other RUS crates depend on:
//! - [`Component`] trait for defining runtime components
//! - [`Message`] trait for typed messages on the internal bus
//! - [`ExecutorAffinity`] for specifying which executor pool a component runs on
//! - Error types with machine-readable error codes

pub mod component;
pub mod context;
pub mod error;
pub mod executor;
pub mod message;

/// Prelude module for convenient imports
pub mod prelude {
    pub use crate::component::{Component, ComponentState};
    pub use crate::context::ComponentContext;
    pub use crate::error::{ComponentError, ErrorCode, TopicError};
    pub use crate::executor::ExecutorAffinity;
    pub use crate::message::Message;
    pub use async_trait::async_trait;
    pub use std::time::Duration;
}

// Re-export commonly used items at crate root
pub use component::{Component, ComponentState};
pub use context::ComponentContext;
pub use error::{ComponentError, ErrorCode, TopicError};
pub use executor::ExecutorAffinity;
pub use message::Message;
