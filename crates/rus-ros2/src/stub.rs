//! Stub implementations for development without ROS 2.
//!
//! This module provides mock implementations of ROS 2 functionality
//! that allow development and testing without a ROS 2 installation.

use tracing::{debug, info, warn};

/// Check if running in stub mode.
pub fn is_stub_mode() -> bool {
    cfg!(feature = "stub")
}

/// Log a stub mode warning.
pub fn warn_stub_mode(operation: &str) {
    warn!(
        operation = operation,
        "Running in stub mode - no actual ROS 2 communication"
    );
}

/// Stub context for ROS 2 operations.
pub struct StubContext {
    initialized: bool,
}

impl StubContext {
    /// Create a new stub context.
    pub fn new() -> Self {
        info!("Initializing ROS 2 stub context (no ROS 2 available)");
        Self { initialized: true }
    }

    /// Check if initialized.
    pub fn is_initialized(&self) -> bool {
        self.initialized
    }

    /// Simulate node discovery.
    pub fn discover_nodes(&self) -> Vec<String> {
        debug!("(stub) Node discovery requested");
        vec![]
    }

    /// Simulate topic discovery.
    pub fn discover_topics(&self) -> Vec<(String, String)> {
        debug!("(stub) Topic discovery requested");
        vec![]
    }

    /// Simulate service discovery.
    pub fn discover_services(&self) -> Vec<(String, String)> {
        debug!("(stub) Service discovery requested");
        vec![]
    }
}

impl Default for StubContext {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_stub_mode() {
        assert!(is_stub_mode());
    }

    #[test]
    fn test_stub_context() {
        let ctx = StubContext::new();
        assert!(ctx.is_initialized());
        assert!(ctx.discover_nodes().is_empty());
    }
}
