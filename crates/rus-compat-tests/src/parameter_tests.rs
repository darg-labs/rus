//! Parameter compatibility tests.
//!
//! Verifies that parameter server behavior matches ROS 2 parameter API.
//! Reference: https://docs.ros.org/en/humble/Concepts/About-ROS-2-Parameters.html

use rus_ros2::parameter::{ParameterDescriptor, ParameterServer, ParameterValue};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Test getting a parameter value.
#[test]
fn test_param_get() {
    let server = ParameterServer::new("test_node");

    server
        .declare("my_param", ParameterValue::Integer(42), None)
        .unwrap();

    let value = server.get("my_param");
    assert_eq!(value, Some(ParameterValue::Integer(42)));
}

/// Test setting a parameter value.
#[test]
fn test_param_set() {
    let server = ParameterServer::new("test_node");

    server
        .declare("my_param", ParameterValue::Integer(10), None)
        .unwrap();

    server.set("my_param", ParameterValue::Integer(20)).unwrap();

    assert_eq!(server.get("my_param"), Some(ParameterValue::Integer(20)));
}

/// Test listing all parameters.
#[test]
fn test_param_list() {
    let server = ParameterServer::new("test_node");

    server
        .declare("param1", ParameterValue::Bool(true), None)
        .unwrap();
    server
        .declare("param2", ParameterValue::Integer(42), None)
        .unwrap();
    server
        .declare("param3", ParameterValue::Double(std::f64::consts::PI), None)
        .unwrap();

    let params = server.list();
    assert_eq!(params.len(), 3);
    assert!(params.contains(&"param1".to_string()));
    assert!(params.contains(&"param2".to_string()));
    assert!(params.contains(&"param3".to_string()));
}

/// Test parameter description.
#[test]
fn test_param_describe() {
    let server = ParameterServer::new("test_node");

    let descriptor = ParameterDescriptor::new("speed", "double")
        .description("Maximum robot speed in m/s")
        .range(0.0, 10.0);

    server
        .declare("speed", ParameterValue::Double(1.5), Some(descriptor))
        .unwrap();

    let desc = server.get_descriptor("speed").unwrap();
    assert_eq!(desc.name, "speed");
    assert_eq!(desc.type_name, "double");
    assert_eq!(desc.description, "Maximum robot speed in m/s");
    assert_eq!(desc.min, Some(0.0));
    assert_eq!(desc.max, Some(10.0));
}

/// Test parameter validation with range.
#[test]
fn test_param_validation_range() {
    let server = ParameterServer::new("test_node");

    let descriptor = ParameterDescriptor::new("speed", "double").range(0.0, 10.0);

    server
        .declare("speed", ParameterValue::Double(5.0), Some(descriptor))
        .unwrap();

    // Valid value
    assert!(server.set("speed", ParameterValue::Double(7.5)).is_ok());

    // Out of range - too high
    assert!(server.set("speed", ParameterValue::Double(15.0)).is_err());

    // Out of range - too low
    assert!(server.set("speed", ParameterValue::Double(-1.0)).is_err());
}

/// Test read-only parameter.
#[test]
fn test_param_read_only() {
    let server = ParameterServer::new("test_node");

    let descriptor = ParameterDescriptor::new("version", "string").read_only(true);

    server
        .declare(
            "version",
            ParameterValue::String("1.0.0".to_string()),
            Some(descriptor),
        )
        .unwrap();

    // Should fail to set
    let result = server.set("version", ParameterValue::String("2.0.0".to_string()));
    assert!(result.is_err());

    // Value should remain unchanged
    assert_eq!(
        server.get("version"),
        Some(ParameterValue::String("1.0.0".to_string()))
    );
}

/// Test parameter change callback.
#[test]
fn test_param_callback() {
    let callback_called = Arc::new(AtomicBool::new(false));
    let callback_called_clone = callback_called.clone();

    let server = ParameterServer::new("test_node");

    server
        .declare_with_callback(
            "callback_param",
            ParameterValue::Integer(0),
            None,
            move |_name, _old, _new| {
                callback_called_clone.store(true, Ordering::SeqCst);
                true // Accept change
            },
        )
        .unwrap();

    server
        .set("callback_param", ParameterValue::Integer(5))
        .unwrap();

    assert!(callback_called.load(Ordering::SeqCst));
}

/// Test callback can reject parameter change.
#[test]
fn test_param_callback_reject() {
    let server = ParameterServer::new("test_node");

    server
        .declare_with_callback(
            "reject_param",
            ParameterValue::Integer(0),
            None,
            |_name, _old, new| {
                // Only accept positive values
                if let Some(v) = new.as_integer() {
                    v > 0
                } else {
                    false
                }
            },
        )
        .unwrap();

    // Positive value should be accepted
    assert!(server
        .set("reject_param", ParameterValue::Integer(5))
        .is_ok());

    // Non-positive value should be rejected
    assert!(server
        .set("reject_param", ParameterValue::Integer(-1))
        .is_err());
    assert!(server
        .set("reject_param", ParameterValue::Integer(0))
        .is_err());

    // Value should be the last accepted value
    assert_eq!(server.get("reject_param"), Some(ParameterValue::Integer(5)));
}

/// Test type mismatch error.
#[test]
fn test_param_type_mismatch() {
    let server = ParameterServer::new("test_node");

    server
        .declare("int_param", ParameterValue::Integer(10), None)
        .unwrap();

    // Setting wrong type should fail
    let result = server.set(
        "int_param",
        ParameterValue::String("not an int".to_string()),
    );
    assert!(result.is_err());
}

/// Test all parameter value types.
#[test]
fn test_param_value_types() {
    let server = ParameterServer::new("test_node");

    // Bool
    server
        .declare("bool_param", ParameterValue::Bool(true), None)
        .unwrap();
    assert_eq!(server.get("bool_param").unwrap().as_bool(), Some(true));

    // Integer
    server
        .declare("int_param", ParameterValue::Integer(42), None)
        .unwrap();
    assert_eq!(server.get("int_param").unwrap().as_integer(), Some(42));

    // Double
    server
        .declare(
            "double_param",
            ParameterValue::Double(std::f64::consts::PI),
            None,
        )
        .unwrap();
    assert!(
        (server.get("double_param").unwrap().as_double().unwrap() - std::f64::consts::PI).abs()
            < 0.001
    );

    // String
    server
        .declare(
            "string_param",
            ParameterValue::String("hello".to_string()),
            None,
        )
        .unwrap();
    assert_eq!(
        server.get("string_param").unwrap().as_string(),
        Some("hello")
    );

    // Arrays
    server
        .declare(
            "int_array",
            ParameterValue::IntegerArray(vec![1, 2, 3]),
            None,
        )
        .unwrap();

    server
        .declare(
            "double_array",
            ParameterValue::DoubleArray(vec![1.0, 2.0, 3.0]),
            None,
        )
        .unwrap();

    server
        .declare(
            "string_array",
            ParameterValue::StringArray(vec!["a".to_string(), "b".to_string()]),
            None,
        )
        .unwrap();
}

/// Test parameter type names.
#[test]
fn test_param_type_names() {
    assert_eq!(ParameterValue::Bool(true).type_name(), "bool");
    assert_eq!(ParameterValue::Integer(0).type_name(), "integer");
    assert_eq!(ParameterValue::Double(0.0).type_name(), "double");
    assert_eq!(ParameterValue::String("".to_string()).type_name(), "string");
    assert_eq!(ParameterValue::ByteArray(vec![]).type_name(), "byte_array");
    assert_eq!(ParameterValue::BoolArray(vec![]).type_name(), "bool_array");
    assert_eq!(
        ParameterValue::IntegerArray(vec![]).type_name(),
        "integer_array"
    );
    assert_eq!(
        ParameterValue::DoubleArray(vec![]).type_name(),
        "double_array"
    );
    assert_eq!(
        ParameterValue::StringArray(vec![]).type_name(),
        "string_array"
    );
}

/// Test undeclare parameter.
#[test]
fn test_param_undeclare() {
    let server = ParameterServer::new("test_node");

    server
        .declare("temp_param", ParameterValue::Integer(0), None)
        .unwrap();
    assert!(server.has("temp_param"));

    let removed = server.undeclare("temp_param");
    assert!(removed);
    assert!(!server.has("temp_param"));
}

/// Test declare duplicate parameter fails.
#[test]
fn test_param_declare_duplicate() {
    let server = ParameterServer::new("test_node");

    server
        .declare("param", ParameterValue::Integer(0), None)
        .unwrap();

    // Second declaration should fail
    let result = server.declare("param", ParameterValue::Integer(1), None);
    assert!(result.is_err());
}

/// Test set nonexistent parameter fails.
#[test]
fn test_param_set_nonexistent() {
    let server = ParameterServer::new("test_node");

    let result = server.set("nonexistent", ParameterValue::Integer(0));
    assert!(result.is_err());
}

/// Test From trait implementations.
#[test]
fn test_param_from_traits() {
    let v: ParameterValue = true.into();
    assert_eq!(v.as_bool(), Some(true));

    let v: ParameterValue = 42i64.into();
    assert_eq!(v.as_integer(), Some(42));

    let v: ParameterValue = 42i32.into();
    assert_eq!(v.as_integer(), Some(42));

    let v: ParameterValue = std::f64::consts::PI.into();
    assert!((v.as_double().unwrap() - std::f64::consts::PI).abs() < 0.001);

    let v: ParameterValue = "hello".into();
    assert_eq!(v.as_string(), Some("hello"));

    let v: ParameterValue = String::from("world").into();
    assert_eq!(v.as_string(), Some("world"));
}

/// Test integer to double conversion.
#[test]
fn test_param_int_to_double() {
    let v = ParameterValue::Integer(42);
    // Integer should be convertible to double
    assert_eq!(v.as_double(), Some(42.0));
}

/// Test parameter server node name.
#[test]
fn test_param_server_node_name() {
    let server = ParameterServer::new("my_robot");
    assert_eq!(server.node_name(), "my_robot");
}

/// Test parameter count.
#[test]
fn test_param_count() {
    let server = ParameterServer::new("test_node");

    assert!(server.is_empty());
    assert_eq!(server.len(), 0);

    server
        .declare("p1", ParameterValue::Integer(1), None)
        .unwrap();
    server
        .declare("p2", ParameterValue::Integer(2), None)
        .unwrap();

    assert!(!server.is_empty());
    assert_eq!(server.len(), 2);
}

/// Test describe_all returns all parameter descriptors.
#[test]
fn test_param_describe_all() {
    let server = ParameterServer::new("test_node");

    server
        .declare(
            "p1",
            ParameterValue::Integer(1),
            Some(ParameterDescriptor::new("p1", "integer").description("First param")),
        )
        .unwrap();

    server
        .declare(
            "p2",
            ParameterValue::Double(2.0),
            Some(ParameterDescriptor::new("p2", "double").description("Second param")),
        )
        .unwrap();

    let descriptors = server.describe_all();
    assert_eq!(descriptors.len(), 2);
}
