//! Log formatting utilities.

use chrono::{DateTime, Utc};
use serde::Serialize;

/// Structured log entry for JSON output.
#[derive(Debug, Serialize)]
pub struct LogEntry {
    /// ISO 8601 timestamp.
    pub timestamp: DateTime<Utc>,
    /// Log level (TRACE, DEBUG, INFO, WARN, ERROR).
    pub level: String,
    /// Target module path.
    pub target: String,
    /// Log message.
    pub message: String,
    /// Component name (if available).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub component: Option<String>,
    /// Request ID for tracing (if available).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    /// Additional fields.
    #[serde(flatten, skip_serializing_if = "Option::is_none")]
    pub fields: Option<serde_json::Value>,
}

impl LogEntry {
    /// Create a new log entry.
    #[must_use]
    pub fn new(level: &str, target: &str, message: String) -> Self {
        Self {
            timestamp: Utc::now(),
            level: level.to_uppercase(),
            target: target.to_string(),
            message,
            component: None,
            request_id: None,
            fields: None,
        }
    }

    /// Set the component name.
    #[must_use]
    pub fn with_component(mut self, component: impl Into<String>) -> Self {
        self.component = Some(component.into());
        self
    }

    /// Set the request ID.
    #[must_use]
    pub fn with_request_id(mut self, request_id: impl Into<String>) -> Self {
        self.request_id = Some(request_id.into());
        self
    }

    /// Set additional fields.
    #[must_use]
    pub fn with_fields(mut self, fields: serde_json::Value) -> Self {
        self.fields = Some(fields);
        self
    }

    /// Convert to JSON string.
    ///
    /// # Panics
    ///
    /// Panics if serialization fails (should never happen for this struct).
    #[must_use]
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("LogEntry serialization should never fail")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_log_entry_creation() {
        let entry = LogEntry::new("info", "rus_runtime", "Test message".to_string());
        assert_eq!(entry.level, "INFO");
        assert_eq!(entry.target, "rus_runtime");
        assert_eq!(entry.message, "Test message");
    }

    #[test]
    fn test_log_entry_with_component() {
        let entry = LogEntry::new("debug", "test", "msg".to_string())
            .with_component("motion_controller");
        assert_eq!(entry.component, Some("motion_controller".to_string()));
    }

    #[test]
    fn test_log_entry_json() {
        let entry = LogEntry::new("error", "test", "Error occurred".to_string())
            .with_component("sensor")
            .with_request_id("req-123");

        let json = entry.to_json();
        assert!(json.contains("\"level\":\"ERROR\""));
        assert!(json.contains("\"component\":\"sensor\""));
        assert!(json.contains("\"request_id\":\"req-123\""));
    }
}
