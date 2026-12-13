//! ROS 2 node abstraction.
//!
//! Provides a node handle for ROS 2 operations.

use crate::qos::QosProfile;
use crate::Ros2Result;

/// Node configuration options.
#[derive(Debug, Clone)]
pub struct NodeOptions {
    /// Node name.
    pub name: String,
    /// Node namespace.
    pub namespace: String,
    /// ROS domain ID.
    pub domain_id: u8,
    /// Enable parameter services.
    pub enable_parameters: bool,
    /// Enable lifecycle services.
    pub enable_lifecycle: bool,
    /// Use intra-process communication when possible.
    pub use_intra_process: bool,
}

impl Default for NodeOptions {
    fn default() -> Self {
        Self {
            name: "rus_node".to_string(),
            namespace: "/".to_string(),
            domain_id: 0,
            enable_parameters: true,
            enable_lifecycle: true,
            use_intra_process: true,
        }
    }
}

impl NodeOptions {
    /// Create new options with a name.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Default::default()
        }
    }

    /// Set the namespace.
    pub fn namespace(mut self, namespace: impl Into<String>) -> Self {
        self.namespace = namespace.into();
        self
    }

    /// Set the domain ID.
    pub fn domain_id(mut self, domain_id: u8) -> Self {
        self.domain_id = domain_id;
        self
    }

    /// Get the fully qualified node name.
    pub fn fully_qualified_name(&self) -> String {
        if self.namespace == "/" {
            format!("/{}", self.name)
        } else {
            format!("{}/{}", self.namespace.trim_end_matches('/'), self.name)
        }
    }
}

/// Handle to a ROS 2 node.
///
/// Provides methods for creating publishers, subscribers, services, etc.
pub struct NodeHandle {
    options: NodeOptions,
    #[cfg(feature = "stub")]
    _stub: (),
}

impl NodeHandle {
    /// Create a new node handle.
    pub fn new(options: NodeOptions) -> Ros2Result<Self> {
        #[cfg(feature = "stub")]
        {
            tracing::info!(
                node = %options.name,
                namespace = %options.namespace,
                domain_id = options.domain_id,
                "(stub) Creating ROS 2 node"
            );
            Ok(Self { options, _stub: () })
        }

        #[cfg(not(feature = "stub"))]
        {
            Err(Ros2Error::Ros2NotAvailable)
        }
    }

    /// Get the node name.
    pub fn name(&self) -> &str {
        &self.options.name
    }

    /// Get the namespace.
    pub fn namespace(&self) -> &str {
        &self.options.namespace
    }

    /// Get the fully qualified name.
    pub fn fully_qualified_name(&self) -> String {
        self.options.fully_qualified_name()
    }

    /// Get the domain ID.
    pub fn domain_id(&self) -> u8 {
        self.options.domain_id
    }

    /// Create a publisher for a topic.
    #[cfg(feature = "stub")]
    pub fn create_publisher<T>(
        &self,
        topic: &str,
        qos: QosProfile,
    ) -> Ros2Result<StubPublisher<T>> {
        tracing::debug!(
            node = %self.options.name,
            topic = topic,
            "(stub) Creating publisher"
        );
        Ok(StubPublisher {
            topic: topic.to_string(),
            qos,
            _marker: std::marker::PhantomData,
        })
    }

    /// Create a subscription to a topic.
    #[cfg(feature = "stub")]
    pub fn create_subscription<T>(
        &self,
        topic: &str,
        qos: QosProfile,
    ) -> Ros2Result<StubSubscription<T>> {
        tracing::debug!(
            node = %self.options.name,
            topic = topic,
            "(stub) Creating subscription"
        );
        Ok(StubSubscription {
            topic: topic.to_string(),
            qos,
            _marker: std::marker::PhantomData,
        })
    }

    /// Spin the node once (process callbacks).
    pub fn spin_once(&self) -> Ros2Result<()> {
        #[cfg(feature = "stub")]
        {
            // In stub mode, nothing to spin
            Ok(())
        }

        #[cfg(not(feature = "stub"))]
        {
            Err(Ros2Error::Ros2NotAvailable)
        }
    }
}

impl std::fmt::Debug for NodeHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NodeHandle")
            .field("name", &self.options.name)
            .field("namespace", &self.options.namespace)
            .field("domain_id", &self.options.domain_id)
            .finish()
    }
}

/// Stub publisher for development without ROS 2.
#[cfg(feature = "stub")]
pub struct StubPublisher<T> {
    topic: String,
    #[allow(dead_code)]
    qos: QosProfile,
    _marker: std::marker::PhantomData<T>,
}

#[cfg(feature = "stub")]
impl<T> StubPublisher<T> {
    /// Publish a message (logs in stub mode).
    pub fn publish(&self, _msg: &T) -> Ros2Result<()> {
        tracing::trace!(topic = %self.topic, "(stub) Publishing message");
        Ok(())
    }

    /// Get the topic name.
    pub fn topic(&self) -> &str {
        &self.topic
    }
}

/// Stub subscription for development without ROS 2.
#[cfg(feature = "stub")]
pub struct StubSubscription<T> {
    topic: String,
    #[allow(dead_code)]
    qos: QosProfile,
    _marker: std::marker::PhantomData<T>,
}

#[cfg(feature = "stub")]
impl<T> StubSubscription<T> {
    /// Get the topic name.
    pub fn topic(&self) -> &str {
        &self.topic
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_node_options() {
        let opts = NodeOptions::new("test_node")
            .namespace("/robot")
            .domain_id(5);

        assert_eq!(opts.name, "test_node");
        assert_eq!(opts.namespace, "/robot");
        assert_eq!(opts.domain_id, 5);
        assert_eq!(opts.fully_qualified_name(), "/robot/test_node");
    }

    #[test]
    fn test_node_options_root_namespace() {
        let opts = NodeOptions::new("test_node");
        assert_eq!(opts.fully_qualified_name(), "/test_node");
    }

    #[test]
    #[cfg(feature = "stub")]
    fn test_stub_node_creation() {
        let opts = NodeOptions::new("test");
        let node = NodeHandle::new(opts).unwrap();
        assert_eq!(node.name(), "test");
    }
}
