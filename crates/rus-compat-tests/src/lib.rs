//! ROS 2 Compatibility Test Suite
//!
//! This crate provides comprehensive tests to verify that the RUS runtime
//! presents a valid ROS 2 interface that is indistinguishable from native
//! ROS 2 nodes.
//!
//! # Test Categories
//!
//! - **Lifecycle Tests**: Verify lifecycle node state machine
//! - **Action Tests**: Verify action server behavior
//! - **Service Tests**: Verify service call semantics
//! - **Parameter Tests**: Verify parameter server API
//! - **TF2 Tests**: Verify transform broadcasting and lookup
//! - **QoS Tests**: Verify Quality of Service handling
//!
//! # Running Tests
//!
//! ```bash
//! # Run all compatibility tests
//! cargo test --package rus-compat-tests
//!
//! # Run specific test category
//! cargo test --package rus-compat-tests lifecycle::
//! cargo test --package rus-compat-tests action::
//! ```

pub mod fixtures;

#[cfg(test)]
mod lifecycle_tests;

#[cfg(test)]
mod action_tests;

#[cfg(test)]
mod service_tests;

#[cfg(test)]
mod parameter_tests;

#[cfg(test)]
mod tf2_tests;

#[cfg(test)]
mod qos_tests;
