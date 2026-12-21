//! Service compatibility tests.
//!
//! Verifies that service behavior matches ROS 2 service semantics.

use rus_ros2::service::{ServiceConfig, ServiceManager};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;

// Test request/response types
#[derive(Debug, Clone, Serialize, Deserialize)]
struct AddTwoIntsRequest {
    a: i64,
    b: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct AddTwoIntsResponse {
    sum: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct TriggerRequest {}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct TriggerResponse {
    success: bool,
    message: String,
}

/// Test basic service call.
#[tokio::test]
async fn test_service_call() {
    let manager = ServiceManager::new();

    manager
        .register_fn(
            ServiceConfig::new("add", "/add_two_ints", "example_interfaces/srv/AddTwoInts"),
            |req: AddTwoIntsRequest| async move { Ok(AddTwoIntsResponse { sum: req.a + req.b }) },
        )
        .unwrap();

    let request = serde_json::json!({ "a": 5, "b": 3 });
    let response = manager.call("/add_two_ints", request).await.unwrap();

    assert_eq!(response["sum"], 8);
}

/// Test service with trigger pattern (no input).
#[tokio::test]
async fn test_service_trigger() {
    let manager = ServiceManager::new();

    manager
        .register_fn(
            ServiceConfig::new("trigger", "/trigger", "std_srvs/srv/Trigger"),
            |_req: TriggerRequest| async move {
                Ok(TriggerResponse {
                    success: true,
                    message: "Triggered!".to_string(),
                })
            },
        )
        .unwrap();

    let request = serde_json::json!({});
    let response = manager.call("/trigger", request).await.unwrap();

    assert_eq!(response["success"], true);
    assert_eq!(response["message"], "Triggered!");
}

/// Test concurrent service calls.
#[tokio::test]
async fn test_service_concurrent() {
    let manager = Arc::new(ServiceManager::new());

    manager
        .register_fn(
            ServiceConfig::new(
                "add",
                "/concurrent_add",
                "example_interfaces/srv/AddTwoInts",
            ),
            |req: AddTwoIntsRequest| async move {
                // Simulate some work
                tokio::time::sleep(Duration::from_millis(10)).await;
                Ok(AddTwoIntsResponse { sum: req.a + req.b })
            },
        )
        .unwrap();

    // Make concurrent calls
    let mut handles = Vec::new();
    for i in 0..10 {
        let mgr = manager.clone();
        handles.push(tokio::spawn(async move {
            let request = serde_json::json!({ "a": i, "b": i });
            mgr.call("/concurrent_add", request).await
        }));
    }

    // All calls should succeed
    for (i, handle) in handles.into_iter().enumerate() {
        let result = handle.await.unwrap();
        assert!(result.is_ok());
        let response = result.unwrap();
        assert_eq!(response["sum"], (i * 2) as i64);
    }
}

/// Test service not found error.
#[tokio::test]
async fn test_service_not_found() {
    let manager = ServiceManager::new();

    let result = manager.call("/nonexistent", serde_json::json!({})).await;

    assert!(result.is_err());
}

/// Test duplicate service registration fails.
#[test]
fn test_service_duplicate_registration() {
    let manager = ServiceManager::new();

    manager
        .register_fn(
            ServiceConfig::new("test", "/test_service", "std_srvs/srv/Trigger"),
            |_: serde_json::Value| async move { Ok(serde_json::json!({})) },
        )
        .unwrap();

    // Second registration should fail
    let result = manager.register_fn(
        ServiceConfig::new("test2", "/test_service", "std_srvs/srv/Trigger"),
        |_: serde_json::Value| async move { Ok(serde_json::json!({})) },
    );

    assert!(result.is_err());
}

/// Test service statistics tracking.
#[tokio::test]
async fn test_service_stats() {
    let manager = ServiceManager::new();

    manager
        .register_fn(
            ServiceConfig::new("stats", "/stats_service", "std_srvs/srv/Trigger"),
            // Take measurable time: an instant handler can average 0 us on a
            // fast machine, since stats are kept in whole microseconds.
            |_: serde_json::Value| async move {
                tokio::time::sleep(std::time::Duration::from_millis(1)).await;
                Ok(serde_json::json!({ "success": true }))
            },
        )
        .unwrap();

    // Call multiple times
    for _ in 0..5 {
        manager
            .call("/stats_service", serde_json::json!({}))
            .await
            .unwrap();
    }

    let service = manager.get("/stats_service").unwrap();
    let stats = service.stats();

    assert_eq!(stats.requests_handled, 5);
    assert_eq!(stats.successes, 5);
    assert_eq!(stats.failures, 0);
    assert!(stats.avg_response_us > 0);
}

/// Test service unregistration.
#[tokio::test]
async fn test_service_unregister() {
    let manager = ServiceManager::new();

    manager
        .register_fn(
            ServiceConfig::new("temp", "/temp_service", "std_srvs/srv/Trigger"),
            |_: serde_json::Value| async move { Ok(serde_json::json!({})) },
        )
        .unwrap();

    // Should work before unregister
    assert!(manager
        .call("/temp_service", serde_json::json!({}))
        .await
        .is_ok());

    // Unregister
    manager.unregister("/temp_service");

    // Should fail after unregister
    assert!(manager
        .call("/temp_service", serde_json::json!({}))
        .await
        .is_err());
}

/// Test service list.
#[test]
fn test_service_list() {
    let manager = ServiceManager::new();

    manager
        .register_fn(
            ServiceConfig::new("svc1", "/service_1", "std_srvs/srv/Trigger"),
            |_: serde_json::Value| async move { Ok(serde_json::json!({})) },
        )
        .unwrap();

    manager
        .register_fn(
            ServiceConfig::new("svc2", "/service_2", "std_srvs/srv/Trigger"),
            |_: serde_json::Value| async move { Ok(serde_json::json!({})) },
        )
        .unwrap();

    let list = manager.list();
    assert_eq!(list.len(), 2);
    assert!(list.contains(&"/service_1".to_string()));
    assert!(list.contains(&"/service_2".to_string()));
}

/// Test service configuration.
#[test]
fn test_service_config() {
    let config = ServiceConfig::new("internal", "/ros/service", "std_srvs/srv/Trigger");

    assert_eq!(config.internal_name, "internal");
    assert_eq!(config.ros_name, "/ros/service");
    assert_eq!(config.ros_type, "std_srvs/srv/Trigger");
}

/// Test service error propagation.
#[tokio::test]
async fn test_service_error() {
    let manager = ServiceManager::new();

    manager
        .register_fn(
            ServiceConfig::new("error", "/error_service", "std_srvs/srv/Trigger"),
            |_: serde_json::Value| async move {
                Err::<serde_json::Value, _>(rus_ros2::Ros2Error::ServiceCreationFailed(
                    "Intentional error".to_string(),
                ))
            },
        )
        .unwrap();

    let result = manager.call("/error_service", serde_json::json!({})).await;

    assert!(result.is_err());

    // Stats should show failure
    let service = manager.get("/error_service").unwrap();
    let stats = service.stats();
    assert_eq!(stats.failures, 1);
}

/// Test service type information.
#[tokio::test]
async fn test_service_type_info() {
    let manager = ServiceManager::new();

    manager
        .register_fn(
            ServiceConfig::new(
                "typed",
                "/typed_service",
                "example_interfaces/srv/AddTwoInts",
            ),
            |req: AddTwoIntsRequest| async move { Ok(AddTwoIntsResponse { sum: req.a + req.b }) },
        )
        .unwrap();

    let service = manager.get("/typed_service").unwrap();
    let config = service.config();

    assert_eq!(config.ros_type, "example_interfaces/srv/AddTwoInts");
}
