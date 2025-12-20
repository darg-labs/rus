//! ROS 2 service support.
//!
//! Maps internal RPC handlers to ROS 2 services.

use crate::qos::QosProfile;
use crate::{Ros2Error, Ros2Result};
use async_trait::async_trait;
use dashmap::DashMap;
use parking_lot::RwLock;
use serde::{de::DeserializeOwned, Serialize};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use tracing::{debug, info, warn};

/// Service request/response handler trait.
#[async_trait]
pub trait ServiceHandler: Send + Sync + 'static {
    /// Request type name.
    fn request_type(&self) -> &'static str;

    /// Response type name.
    fn response_type(&self) -> &'static str;

    /// Handle a request (JSON in, JSON out for type erasure).
    async fn handle(&self, request: serde_json::Value) -> Ros2Result<serde_json::Value>;
}

/// Typed service handler implementation.
pub struct TypedServiceHandler<Req, Res, F, Fut>
where
    Req: DeserializeOwned + Send + 'static,
    Res: Serialize + Send + 'static,
    F: Fn(Req) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Ros2Result<Res>> + Send + 'static,
{
    handler: F,
    _marker: std::marker::PhantomData<(Req, Res)>,
}

impl<Req, Res, F, Fut> TypedServiceHandler<Req, Res, F, Fut>
where
    Req: DeserializeOwned + Send + 'static,
    Res: Serialize + Send + 'static,
    F: Fn(Req) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Ros2Result<Res>> + Send + 'static,
{
    /// Create a new typed service handler.
    pub fn new(handler: F) -> Self {
        Self {
            handler,
            _marker: std::marker::PhantomData,
        }
    }
}

#[async_trait]
impl<Req, Res, F, Fut> ServiceHandler for TypedServiceHandler<Req, Res, F, Fut>
where
    Req: DeserializeOwned + Send + Sync + 'static,
    Res: Serialize + Send + Sync + 'static,
    F: Fn(Req) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Ros2Result<Res>> + Send + 'static,
{
    fn request_type(&self) -> &'static str {
        std::any::type_name::<Req>()
    }

    fn response_type(&self) -> &'static str {
        std::any::type_name::<Res>()
    }

    async fn handle(&self, request: serde_json::Value) -> Ros2Result<serde_json::Value> {
        let req: Req = serde_json::from_value(request)
            .map_err(|e| Ros2Error::SerializationError(e.to_string()))?;

        let res = (self.handler)(req).await?;

        serde_json::to_value(res).map_err(|e| Ros2Error::SerializationError(e.to_string()))
    }
}

/// Configuration for a service.
#[derive(Debug, Clone)]
pub struct ServiceConfig {
    /// Internal service name.
    pub internal_name: String,
    /// ROS service name.
    pub ros_name: String,
    /// ROS service type (e.g., "std_srvs/srv/Trigger").
    pub ros_type: String,
    /// QoS profile.
    pub qos: QosProfile,
}

impl ServiceConfig {
    /// Create a new service config.
    pub fn new(
        internal_name: impl Into<String>,
        ros_name: impl Into<String>,
        ros_type: impl Into<String>,
    ) -> Self {
        Self {
            internal_name: internal_name.into(),
            ros_name: ros_name.into(),
            ros_type: ros_type.into(),
            qos: QosProfile::default(),
        }
    }

    /// Set QoS profile.
    pub fn with_qos(mut self, qos: QosProfile) -> Self {
        self.qos = qos;
        self
    }
}

/// Statistics for a service.
#[derive(Debug, Clone, Default)]
pub struct ServiceStats {
    /// Total requests handled.
    pub requests_handled: u64,
    /// Successful responses.
    pub successes: u64,
    /// Failed responses.
    pub failures: u64,
    /// Average response time in microseconds.
    pub avg_response_us: u64,
}

/// A registered service.
pub struct Service {
    config: ServiceConfig,
    handler: Arc<dyn ServiceHandler>,
    stats: RwLock<ServiceStats>,
}

impl Service {
    /// Create a new service.
    pub fn new(config: ServiceConfig, handler: Arc<dyn ServiceHandler>) -> Self {
        Self {
            config,
            handler,
            stats: RwLock::new(ServiceStats::default()),
        }
    }

    /// Get the service configuration.
    pub fn config(&self) -> &ServiceConfig {
        &self.config
    }

    /// Get the service statistics.
    pub fn stats(&self) -> ServiceStats {
        self.stats.read().clone()
    }

    /// Handle a request.
    pub async fn handle(&self, request: serde_json::Value) -> Ros2Result<serde_json::Value> {
        let start = std::time::Instant::now();

        let result = self.handler.handle(request).await;

        let elapsed = start.elapsed().as_micros() as u64;

        // Update stats
        {
            let mut stats = self.stats.write();
            stats.requests_handled += 1;
            match &result {
                Ok(_) => stats.successes += 1,
                Err(_) => stats.failures += 1,
            }
            // Rolling average
            stats.avg_response_us =
                (stats.avg_response_us * (stats.requests_handled - 1) + elapsed)
                    / stats.requests_handled;
        }

        result
    }
}

impl std::fmt::Debug for Service {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Service")
            .field("internal_name", &self.config.internal_name)
            .field("ros_name", &self.config.ros_name)
            .field("ros_type", &self.config.ros_type)
            .field("stats", &self.stats())
            .finish()
    }
}

/// Manager for ROS 2 services.
pub struct ServiceManager {
    services: DashMap<String, Arc<Service>>,
}

impl ServiceManager {
    /// Create a new service manager.
    pub fn new() -> Self {
        Self {
            services: DashMap::new(),
        }
    }

    /// Register a service.
    pub fn register(
        &self,
        config: ServiceConfig,
        handler: Arc<dyn ServiceHandler>,
    ) -> Ros2Result<()> {
        let name = config.ros_name.clone();

        if self.services.contains_key(&name) {
            return Err(Ros2Error::ServiceCreationFailed(format!(
                "Service already registered: {}",
                name
            )));
        }

        info!(
            internal = %config.internal_name,
            ros = %config.ros_name,
            ros_type = %config.ros_type,
            "Registering service"
        );

        let service = Arc::new(Service::new(config, handler));
        self.services.insert(name, service);
        Ok(())
    }

    /// Register a typed service with a closure.
    pub fn register_fn<Req, Res, F, Fut>(
        &self,
        config: ServiceConfig,
        handler: F,
    ) -> Ros2Result<()>
    where
        Req: DeserializeOwned + Send + Sync + 'static,
        Res: Serialize + Send + Sync + 'static,
        F: Fn(Req) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Ros2Result<Res>> + Send + 'static,
    {
        let typed_handler = TypedServiceHandler::new(handler);
        self.register(config, Arc::new(typed_handler))
    }

    /// Unregister a service.
    pub fn unregister(&self, ros_name: &str) {
        if self.services.remove(ros_name).is_some() {
            info!(ros_name = ros_name, "Unregistered service");
        }
    }

    /// Get a service by ROS name.
    pub fn get(&self, ros_name: &str) -> Option<Arc<Service>> {
        self.services.get(ros_name).map(|r| r.clone())
    }

    /// Call a service.
    pub async fn call(
        &self,
        ros_name: &str,
        request: serde_json::Value,
    ) -> Ros2Result<serde_json::Value> {
        let service = self
            .get(ros_name)
            .ok_or_else(|| Ros2Error::ServiceCreationFailed(format!("Service not found: {}", ros_name)))?;

        service.handle(request).await
    }

    /// List all registered services.
    pub fn list(&self) -> Vec<String> {
        self.services.iter().map(|r| r.key().clone()).collect()
    }

    /// Get the number of registered services.
    pub fn len(&self) -> usize {
        self.services.len()
    }

    /// Check if empty.
    pub fn is_empty(&self) -> bool {
        self.services.is_empty()
    }
}

impl Default for ServiceManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug, serde::Deserialize)]
    struct AddRequest {
        a: i32,
        b: i32,
    }

    #[derive(Debug, serde::Serialize)]
    struct AddResponse {
        sum: i32,
    }

    #[tokio::test]
    async fn test_service_handler() {
        let manager = ServiceManager::new();

        manager
            .register_fn(
                ServiceConfig::new("add", "/add_two_ints", "example_interfaces/srv/AddTwoInts"),
                |req: AddRequest| async move { Ok(AddResponse { sum: req.a + req.b }) },
            )
            .unwrap();

        assert_eq!(manager.len(), 1);

        let request = serde_json::json!({ "a": 5, "b": 3 });
        let response = manager.call("/add_two_ints", request).await.unwrap();

        assert_eq!(response["sum"], 8);
    }

    #[tokio::test]
    async fn test_service_stats() {
        let manager = ServiceManager::new();

        manager
            .register_fn(
                ServiceConfig::new("echo", "/echo", "std_srvs/srv/Trigger"),
                |_: serde_json::Value| async move { Ok(serde_json::json!({"success": true})) },
            )
            .unwrap();

        // Call multiple times
        for _ in 0..5 {
            manager.call("/echo", serde_json::json!({})).await.unwrap();
        }

        let service = manager.get("/echo").unwrap();
        let stats = service.stats();
        assert_eq!(stats.requests_handled, 5);
        assert_eq!(stats.successes, 5);
        assert_eq!(stats.failures, 0);
    }

    #[test]
    fn test_service_config() {
        let config = ServiceConfig::new("internal", "/ros/service", "std_srvs/srv/Trigger");
        assert_eq!(config.internal_name, "internal");
        assert_eq!(config.ros_name, "/ros/service");
        assert_eq!(config.ros_type, "std_srvs/srv/Trigger");
    }

    #[test]
    fn test_duplicate_service() {
        let manager = ServiceManager::new();

        manager
            .register_fn(
                ServiceConfig::new("test", "/test", "std_srvs/srv/Trigger"),
                |_: serde_json::Value| async move { Ok(serde_json::json!({})) },
            )
            .unwrap();

        // Should fail - duplicate
        let result = manager.register_fn(
            ServiceConfig::new("test2", "/test", "std_srvs/srv/Trigger"),
            |_: serde_json::Value| async move { Ok(serde_json::json!({})) },
        );

        assert!(result.is_err());
    }
}
