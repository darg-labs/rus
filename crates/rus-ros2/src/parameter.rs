//! ROS 2 parameter server support.
//!
//! Mirrors internal parameters to ROS 2 parameter API.

use crate::{Ros2Error, Ros2Result};
use dashmap::DashMap;
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tracing::{debug, info, warn};

/// Parameter value types (matches ROS 2 parameter types).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ParameterValue {
    /// Boolean value.
    Bool(bool),
    /// Integer value (i64).
    Integer(i64),
    /// Floating point value.
    Double(f64),
    /// String value.
    String(String),
    /// Byte array.
    ByteArray(Vec<u8>),
    /// Boolean array.
    BoolArray(Vec<bool>),
    /// Integer array.
    IntegerArray(Vec<i64>),
    /// Double array.
    DoubleArray(Vec<f64>),
    /// String array.
    StringArray(Vec<String>),
}

impl ParameterValue {
    /// Get the type name.
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Bool(_) => "bool",
            Self::Integer(_) => "integer",
            Self::Double(_) => "double",
            Self::String(_) => "string",
            Self::ByteArray(_) => "byte_array",
            Self::BoolArray(_) => "bool_array",
            Self::IntegerArray(_) => "integer_array",
            Self::DoubleArray(_) => "double_array",
            Self::StringArray(_) => "string_array",
        }
    }

    /// Try to get as bool.
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(v) => Some(*v),
            _ => None,
        }
    }

    /// Try to get as integer.
    pub fn as_integer(&self) -> Option<i64> {
        match self {
            Self::Integer(v) => Some(*v),
            _ => None,
        }
    }

    /// Try to get as double.
    pub fn as_double(&self) -> Option<f64> {
        match self {
            Self::Double(v) => Some(*v),
            Self::Integer(v) => Some(*v as f64),
            _ => None,
        }
    }

    /// Try to get as string.
    pub fn as_string(&self) -> Option<&str> {
        match self {
            Self::String(v) => Some(v),
            _ => None,
        }
    }
}

impl From<bool> for ParameterValue {
    fn from(v: bool) -> Self {
        Self::Bool(v)
    }
}

impl From<i64> for ParameterValue {
    fn from(v: i64) -> Self {
        Self::Integer(v)
    }
}

impl From<i32> for ParameterValue {
    fn from(v: i32) -> Self {
        Self::Integer(v as i64)
    }
}

impl From<f64> for ParameterValue {
    fn from(v: f64) -> Self {
        Self::Double(v)
    }
}

impl From<String> for ParameterValue {
    fn from(v: String) -> Self {
        Self::String(v)
    }
}

impl From<&str> for ParameterValue {
    fn from(v: &str) -> Self {
        Self::String(v.to_string())
    }
}

/// Parameter descriptor (metadata).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParameterDescriptor {
    /// Parameter name.
    pub name: String,
    /// Parameter type.
    pub type_name: String,
    /// Human-readable description.
    pub description: String,
    /// Whether the parameter is read-only.
    pub read_only: bool,
    /// Minimum value (for numeric types).
    pub min: Option<f64>,
    /// Maximum value (for numeric types).
    pub max: Option<f64>,
    /// Additional constraints description.
    pub additional_constraints: String,
}

impl ParameterDescriptor {
    /// Create a new parameter descriptor.
    pub fn new(name: impl Into<String>, type_name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            type_name: type_name.into(),
            description: String::new(),
            read_only: false,
            min: None,
            max: None,
            additional_constraints: String::new(),
        }
    }

    /// Set description.
    pub fn description(mut self, desc: impl Into<String>) -> Self {
        self.description = desc.into();
        self
    }

    /// Set read-only flag.
    pub fn read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
        self
    }

    /// Set numeric range.
    pub fn range(mut self, min: f64, max: f64) -> Self {
        self.min = Some(min);
        self.max = Some(max);
        self
    }
}

/// Callback for parameter changes.
pub type ParameterCallback =
    Box<dyn Fn(&str, &ParameterValue, &ParameterValue) -> bool + Send + Sync>;

/// A stored parameter with metadata.
struct StoredParameter {
    value: ParameterValue,
    descriptor: ParameterDescriptor,
    callback: Option<ParameterCallback>,
}

/// Parameter server for ROS 2 compatibility.
pub struct ParameterServer {
    node_name: String,
    parameters: DashMap<String, StoredParameter>,
}

impl ParameterServer {
    /// Create a new parameter server.
    pub fn new(node_name: impl Into<String>) -> Self {
        Self {
            node_name: node_name.into(),
            parameters: DashMap::new(),
        }
    }

    /// Get the node name.
    pub fn node_name(&self) -> &str {
        &self.node_name
    }

    /// Declare a parameter with a default value.
    pub fn declare(
        &self,
        name: impl Into<String>,
        default: ParameterValue,
        descriptor: Option<ParameterDescriptor>,
    ) -> Ros2Result<()> {
        let name = name.into();

        if self.parameters.contains_key(&name) {
            return Err(Ros2Error::ParameterError(format!(
                "Parameter already declared: {}",
                name
            )));
        }

        let desc =
            descriptor.unwrap_or_else(|| ParameterDescriptor::new(&name, default.type_name()));

        info!(
            node = %self.node_name,
            parameter = %name,
            type_name = %desc.type_name,
            "Parameter declared"
        );

        self.parameters.insert(
            name,
            StoredParameter {
                value: default,
                descriptor: desc,
                callback: None,
            },
        );

        Ok(())
    }

    /// Declare a parameter with a callback for changes.
    pub fn declare_with_callback<F>(
        &self,
        name: impl Into<String>,
        default: ParameterValue,
        descriptor: Option<ParameterDescriptor>,
        callback: F,
    ) -> Ros2Result<()>
    where
        F: Fn(&str, &ParameterValue, &ParameterValue) -> bool + Send + Sync + 'static,
    {
        let name = name.into();

        if self.parameters.contains_key(&name) {
            return Err(Ros2Error::ParameterError(format!(
                "Parameter already declared: {}",
                name
            )));
        }

        let desc =
            descriptor.unwrap_or_else(|| ParameterDescriptor::new(&name, default.type_name()));

        self.parameters.insert(
            name.clone(),
            StoredParameter {
                value: default,
                descriptor: desc,
                callback: Some(Box::new(callback)),
            },
        );

        info!(
            node = %self.node_name,
            parameter = %name,
            "Parameter declared with callback"
        );

        Ok(())
    }

    /// Get a parameter value.
    pub fn get(&self, name: &str) -> Option<ParameterValue> {
        self.parameters.get(name).map(|p| p.value.clone())
    }

    /// Get a parameter descriptor.
    pub fn get_descriptor(&self, name: &str) -> Option<ParameterDescriptor> {
        self.parameters.get(name).map(|p| p.descriptor.clone())
    }

    /// Set a parameter value.
    pub fn set(&self, name: &str, value: ParameterValue) -> Ros2Result<()> {
        let mut entry = self
            .parameters
            .get_mut(name)
            .ok_or_else(|| Ros2Error::ParameterError(format!("Parameter not found: {}", name)))?;

        // Check read-only
        if entry.descriptor.read_only {
            return Err(Ros2Error::ParameterError(format!(
                "Parameter is read-only: {}",
                name
            )));
        }

        // Check type matches
        if entry.value.type_name() != value.type_name() {
            return Err(Ros2Error::ParameterError(format!(
                "Type mismatch for {}: expected {}, got {}",
                name,
                entry.value.type_name(),
                value.type_name()
            )));
        }

        // Check range constraints
        if let (Some(min), Some(max)) = (entry.descriptor.min, entry.descriptor.max) {
            if let Some(v) = value.as_double() {
                if v < min || v > max {
                    return Err(Ros2Error::ParameterError(format!(
                        "Value {} out of range [{}, {}] for {}",
                        v, min, max, name
                    )));
                }
            }
        }

        // Call callback if present
        if let Some(ref callback) = entry.callback {
            if !callback(name, &entry.value, &value) {
                return Err(Ros2Error::ParameterError(format!(
                    "Parameter change rejected by callback: {}",
                    name
                )));
            }
        }

        debug!(
            node = %self.node_name,
            parameter = name,
            old = ?entry.value,
            new = ?value,
            "Parameter updated"
        );

        entry.value = value;
        Ok(())
    }

    /// List all parameter names.
    pub fn list(&self) -> Vec<String> {
        self.parameters.iter().map(|r| r.key().clone()).collect()
    }

    /// Get all parameters with their descriptors.
    pub fn describe_all(&self) -> Vec<ParameterDescriptor> {
        self.parameters
            .iter()
            .map(|r| r.descriptor.clone())
            .collect()
    }

    /// Check if a parameter exists.
    pub fn has(&self, name: &str) -> bool {
        self.parameters.contains_key(name)
    }

    /// Get the number of parameters.
    pub fn len(&self) -> usize {
        self.parameters.len()
    }

    /// Check if empty.
    pub fn is_empty(&self) -> bool {
        self.parameters.is_empty()
    }

    /// Undeclare a parameter.
    pub fn undeclare(&self, name: &str) -> bool {
        self.parameters.remove(name).is_some()
    }
}

impl std::fmt::Debug for ParameterServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ParameterServer")
            .field("node_name", &self.node_name)
            .field("parameter_count", &self.len())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parameter_value_types() {
        assert_eq!(ParameterValue::Bool(true).type_name(), "bool");
        assert_eq!(ParameterValue::Integer(42).type_name(), "integer");
        assert_eq!(ParameterValue::Double(3.14).type_name(), "double");
        assert_eq!(ParameterValue::String("test".into()).type_name(), "string");
    }

    #[test]
    fn test_parameter_value_conversions() {
        let v = ParameterValue::Bool(true);
        assert_eq!(v.as_bool(), Some(true));

        let v = ParameterValue::Integer(42);
        assert_eq!(v.as_integer(), Some(42));
        assert_eq!(v.as_double(), Some(42.0));

        let v = ParameterValue::String("hello".into());
        assert_eq!(v.as_string(), Some("hello"));
    }

    #[test]
    fn test_parameter_from_traits() {
        let v: ParameterValue = true.into();
        assert_eq!(v.as_bool(), Some(true));

        let v: ParameterValue = 42i64.into();
        assert_eq!(v.as_integer(), Some(42));

        let v: ParameterValue = "test".into();
        assert_eq!(v.as_string(), Some("test"));
    }

    #[test]
    fn test_parameter_server_basic() {
        let server = ParameterServer::new("test_node");

        server
            .declare("my_param", ParameterValue::Integer(10), None)
            .unwrap();

        assert!(server.has("my_param"));
        assert_eq!(server.get("my_param"), Some(ParameterValue::Integer(10)));

        server.set("my_param", ParameterValue::Integer(20)).unwrap();
        assert_eq!(server.get("my_param"), Some(ParameterValue::Integer(20)));
    }

    #[test]
    fn test_parameter_read_only() {
        let server = ParameterServer::new("test_node");

        server
            .declare(
                "readonly_param",
                ParameterValue::Bool(true),
                Some(ParameterDescriptor::new("readonly_param", "bool").read_only(true)),
            )
            .unwrap();

        let result = server.set("readonly_param", ParameterValue::Bool(false));
        assert!(result.is_err());
    }

    #[test]
    fn test_parameter_range() {
        let server = ParameterServer::new("test_node");

        server
            .declare(
                "bounded_param",
                ParameterValue::Double(5.0),
                Some(ParameterDescriptor::new("bounded_param", "double").range(0.0, 10.0)),
            )
            .unwrap();

        // Valid value
        server
            .set("bounded_param", ParameterValue::Double(7.0))
            .unwrap();

        // Out of range
        let result = server.set("bounded_param", ParameterValue::Double(15.0));
        assert!(result.is_err());
    }

    #[test]
    fn test_parameter_type_mismatch() {
        let server = ParameterServer::new("test_node");

        server
            .declare("int_param", ParameterValue::Integer(10), None)
            .unwrap();

        // Wrong type
        let result = server.set("int_param", ParameterValue::String("not an int".into()));
        assert!(result.is_err());
    }

    #[test]
    fn test_parameter_callback() {
        use std::sync::atomic::{AtomicBool, Ordering};

        let callback_called = Arc::new(AtomicBool::new(false));
        let callback_called_clone = callback_called.clone();

        let server = ParameterServer::new("test_node");

        server
            .declare_with_callback(
                "callback_param",
                ParameterValue::Integer(0),
                None,
                move |_name, _old, _new| {
                    callback_called_clone.store(true, Ordering::Relaxed);
                    true // Accept change
                },
            )
            .unwrap();

        server
            .set("callback_param", ParameterValue::Integer(5))
            .unwrap();
        assert!(callback_called.load(Ordering::Relaxed));
    }

    #[test]
    fn test_parameter_callback_reject() {
        let server = ParameterServer::new("test_node");

        server
            .declare_with_callback(
                "reject_param",
                ParameterValue::Integer(0),
                None,
                |_name, _old, _new| false, // Reject all changes
            )
            .unwrap();

        let result = server.set("reject_param", ParameterValue::Integer(5));
        assert!(result.is_err());
    }

    #[test]
    fn test_parameter_list() {
        let server = ParameterServer::new("test_node");

        server
            .declare("param1", ParameterValue::Bool(true), None)
            .unwrap();
        server
            .declare("param2", ParameterValue::Integer(42), None)
            .unwrap();
        server
            .declare("param3", ParameterValue::String("test".into()), None)
            .unwrap();

        let names = server.list();
        assert_eq!(names.len(), 3);
        assert!(names.contains(&"param1".to_string()));
        assert!(names.contains(&"param2".to_string()));
        assert!(names.contains(&"param3".to_string()));
    }
}
