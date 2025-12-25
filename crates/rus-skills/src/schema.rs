//! Skill schema for JSON Schema generation.
//!
//! This module provides schema definitions that can be used to generate
//! LLM tool definitions (e.g., for Claude, GPT function calling).

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Parameter type for skill inputs/outputs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParameterType {
    /// String value.
    String,
    /// Integer value.
    Integer,
    /// Floating-point number.
    Number,
    /// Boolean value.
    Boolean,
    /// Array of values.
    Array {
        /// Type of array items.
        items: Box<ParameterType>,
    },
    /// Object with properties.
    Object {
        /// Object properties.
        properties: HashMap<String, ParameterSchema>,
    },
    /// Enumeration of allowed values.
    Enum {
        /// Allowed values.
        values: Vec<String>,
    },
    /// Any JSON value.
    Any,
}

impl Default for ParameterType {
    fn default() -> Self {
        Self::Any
    }
}

impl ParameterType {
    /// Get the JSON Schema type string.
    pub fn json_schema_type(&self) -> &'static str {
        match self {
            ParameterType::String => "string",
            ParameterType::Integer => "integer",
            ParameterType::Number => "number",
            ParameterType::Boolean => "boolean",
            ParameterType::Array { .. } => "array",
            ParameterType::Object { .. } => "object",
            ParameterType::Enum { .. } => "string",
            ParameterType::Any => "object",
        }
    }
}

/// Schema for a single parameter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParameterSchema {
    /// Parameter name.
    pub name: String,

    /// Parameter type.
    #[serde(rename = "type")]
    pub param_type: ParameterType,

    /// Human-readable description.
    pub description: String,

    /// Whether the parameter is required.
    #[serde(default)]
    pub required: bool,

    /// Default value if not provided.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default: Option<serde_json::Value>,

    /// Example value for documentation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub example: Option<serde_json::Value>,

    /// Minimum value (for numbers).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minimum: Option<f64>,

    /// Maximum value (for numbers).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub maximum: Option<f64>,

    /// Minimum length (for strings/arrays).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_length: Option<usize>,

    /// Maximum length (for strings/arrays).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_length: Option<usize>,

    /// Pattern for string validation (regex).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
}

impl ParameterSchema {
    /// Create a new required string parameter.
    pub fn string(name: impl Into<String>, description: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            param_type: ParameterType::String,
            description: description.into(),
            required: true,
            default: None,
            example: None,
            minimum: None,
            maximum: None,
            min_length: None,
            max_length: None,
            pattern: None,
        }
    }

    /// Create a new required number parameter.
    pub fn number(name: impl Into<String>, description: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            param_type: ParameterType::Number,
            description: description.into(),
            required: true,
            default: None,
            example: None,
            minimum: None,
            maximum: None,
            min_length: None,
            max_length: None,
            pattern: None,
        }
    }

    /// Create a new required integer parameter.
    pub fn integer(name: impl Into<String>, description: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            param_type: ParameterType::Integer,
            description: description.into(),
            required: true,
            default: None,
            example: None,
            minimum: None,
            maximum: None,
            min_length: None,
            max_length: None,
            pattern: None,
        }
    }

    /// Create a new required boolean parameter.
    pub fn boolean(name: impl Into<String>, description: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            param_type: ParameterType::Boolean,
            description: description.into(),
            required: true,
            default: None,
            example: None,
            minimum: None,
            maximum: None,
            min_length: None,
            max_length: None,
            pattern: None,
        }
    }

    /// Create an enum parameter.
    pub fn enumeration(
        name: impl Into<String>,
        description: impl Into<String>,
        values: Vec<String>,
    ) -> Self {
        Self {
            name: name.into(),
            param_type: ParameterType::Enum { values },
            description: description.into(),
            required: true,
            default: None,
            example: None,
            minimum: None,
            maximum: None,
            min_length: None,
            max_length: None,
            pattern: None,
        }
    }

    /// Make this parameter optional.
    pub fn optional(mut self) -> Self {
        self.required = false;
        self
    }

    /// Set a default value.
    pub fn with_default(mut self, value: serde_json::Value) -> Self {
        self.default = Some(value);
        self.required = false;
        self
    }

    /// Set an example value.
    pub fn with_example(mut self, value: serde_json::Value) -> Self {
        self.example = Some(value);
        self
    }

    /// Set minimum value.
    pub fn with_minimum(mut self, min: f64) -> Self {
        self.minimum = Some(min);
        self
    }

    /// Set maximum value.
    pub fn with_maximum(mut self, max: f64) -> Self {
        self.maximum = Some(max);
        self
    }

    /// Set range (minimum and maximum).
    pub fn with_range(mut self, min: f64, max: f64) -> Self {
        self.minimum = Some(min);
        self.maximum = Some(max);
        self
    }
}

/// Complete schema for a skill.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillSchema {
    /// Skill name.
    pub name: String,

    /// Human-readable description.
    pub description: String,

    /// Input parameters.
    pub inputs: Vec<ParameterSchema>,

    /// Output schema.
    pub output: Option<ParameterSchema>,

    /// Feedback schema (for progress updates).
    pub feedback: Option<ParameterSchema>,

    /// Schema version.
    #[serde(default = "default_version")]
    pub version: String,
}

fn default_version() -> String {
    "1.0".to_string()
}

impl SkillSchema {
    /// Create a new skill schema.
    pub fn new(name: impl Into<String>, description: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            description: description.into(),
            inputs: Vec::new(),
            output: None,
            feedback: None,
            version: default_version(),
        }
    }

    /// Add an input parameter.
    pub fn with_input(mut self, param: ParameterSchema) -> Self {
        self.inputs.push(param);
        self
    }

    /// Set the output schema.
    pub fn with_output(mut self, output: ParameterSchema) -> Self {
        self.output = Some(output);
        self
    }

    /// Set the feedback schema.
    pub fn with_feedback(mut self, feedback: ParameterSchema) -> Self {
        self.feedback = Some(feedback);
        self
    }

    /// Get required input parameter names.
    pub fn required_inputs(&self) -> Vec<&str> {
        self.inputs
            .iter()
            .filter(|p| p.required)
            .map(|p| p.name.as_str())
            .collect()
    }

    /// Generate JSON Schema representation.
    pub fn to_json_schema(&self) -> serde_json::Value {
        let mut properties = serde_json::Map::new();
        let mut required = Vec::new();

        for input in &self.inputs {
            let mut prop = serde_json::Map::new();
            prop.insert("type".to_string(), serde_json::json!(input.param_type.json_schema_type()));
            prop.insert("description".to_string(), serde_json::json!(input.description));

            if let ParameterType::Enum { values } = &input.param_type {
                prop.insert("enum".to_string(), serde_json::json!(values));
            }

            if let Some(min) = input.minimum {
                prop.insert("minimum".to_string(), serde_json::json!(min));
            }
            if let Some(max) = input.maximum {
                prop.insert("maximum".to_string(), serde_json::json!(max));
            }
            if let Some(default) = &input.default {
                prop.insert("default".to_string(), default.clone());
            }

            properties.insert(input.name.clone(), serde_json::Value::Object(prop));

            if input.required {
                required.push(input.name.clone());
            }
        }

        serde_json::json!({
            "type": "object",
            "properties": properties,
            "required": required
        })
    }

    /// Generate LLM tool definition (Claude/Anthropic format).
    pub fn to_tool_definition(&self) -> serde_json::Value {
        serde_json::json!({
            "name": self.name,
            "description": self.description,
            "input_schema": self.to_json_schema()
        })
    }

    /// Validate input against schema.
    pub fn validate_input(&self, input: &serde_json::Value) -> Result<(), String> {
        let obj = input.as_object().ok_or("Input must be an object")?;

        // Check required parameters
        for param in &self.inputs {
            if param.required && !obj.contains_key(&param.name) {
                if param.default.is_none() {
                    return Err(format!("Missing required parameter: {}", param.name));
                }
            }
        }

        // Validate types
        for param in &self.inputs {
            if let Some(value) = obj.get(&param.name) {
                self.validate_type(value, &param.param_type, &param.name)?;

                // Validate constraints
                if let Some(min) = param.minimum {
                    if let Some(n) = value.as_f64() {
                        if n < min {
                            return Err(format!(
                                "Parameter '{}' must be >= {}",
                                param.name, min
                            ));
                        }
                    }
                }
                if let Some(max) = param.maximum {
                    if let Some(n) = value.as_f64() {
                        if n > max {
                            return Err(format!(
                                "Parameter '{}' must be <= {}",
                                param.name, max
                            ));
                        }
                    }
                }
            }
        }

        Ok(())
    }

    fn validate_type(
        &self,
        value: &serde_json::Value,
        expected: &ParameterType,
        name: &str,
    ) -> Result<(), String> {
        match expected {
            ParameterType::String => {
                if !value.is_string() {
                    return Err(format!("Parameter '{}' must be a string", name));
                }
            }
            ParameterType::Integer => {
                if !value.is_i64() && !value.is_u64() {
                    return Err(format!("Parameter '{}' must be an integer", name));
                }
            }
            ParameterType::Number => {
                if !value.is_number() {
                    return Err(format!("Parameter '{}' must be a number", name));
                }
            }
            ParameterType::Boolean => {
                if !value.is_boolean() {
                    return Err(format!("Parameter '{}' must be a boolean", name));
                }
            }
            ParameterType::Array { items } => {
                let arr = value
                    .as_array()
                    .ok_or_else(|| format!("Parameter '{}' must be an array", name))?;
                for (i, item) in arr.iter().enumerate() {
                    self.validate_type(item, items, &format!("{}[{}]", name, i))?;
                }
            }
            ParameterType::Object { .. } => {
                if !value.is_object() {
                    return Err(format!("Parameter '{}' must be an object", name));
                }
            }
            ParameterType::Enum { values } => {
                let s = value
                    .as_str()
                    .ok_or_else(|| format!("Parameter '{}' must be a string", name))?;
                if !values.contains(&s.to_string()) {
                    return Err(format!(
                        "Parameter '{}' must be one of: {:?}",
                        name, values
                    ));
                }
            }
            ParameterType::Any => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parameter_schema_builder() {
        let param = ParameterSchema::number("x", "X coordinate")
            .with_range(0.0, 100.0)
            .with_example(serde_json::json!(50.0));

        assert_eq!(param.name, "x");
        assert!(param.required);
        assert_eq!(param.minimum, Some(0.0));
        assert_eq!(param.maximum, Some(100.0));
    }

    #[test]
    fn test_skill_schema() {
        let schema = SkillSchema::new("navigate_to", "Navigate to a position")
            .with_input(ParameterSchema::number("x", "X coordinate"))
            .with_input(ParameterSchema::number("y", "Y coordinate"))
            .with_input(
                ParameterSchema::number("speed", "Movement speed")
                    .optional()
                    .with_default(serde_json::json!(1.0)),
            );

        assert_eq!(schema.name, "navigate_to");
        assert_eq!(schema.inputs.len(), 3);
        assert_eq!(schema.required_inputs(), vec!["x", "y"]);
    }

    #[test]
    fn test_json_schema_generation() {
        let schema = SkillSchema::new("test", "Test skill")
            .with_input(ParameterSchema::string("name", "The name"));

        let json_schema = schema.to_json_schema();
        assert_eq!(json_schema["type"], "object");
        assert!(json_schema["properties"]["name"].is_object());
        assert_eq!(json_schema["required"], serde_json::json!(["name"]));
    }

    #[test]
    fn test_input_validation() {
        let schema = SkillSchema::new("test", "Test skill")
            .with_input(ParameterSchema::number("x", "X value").with_range(0.0, 10.0));

        // Valid input
        assert!(schema.validate_input(&serde_json::json!({"x": 5.0})).is_ok());

        // Missing required
        assert!(schema.validate_input(&serde_json::json!({})).is_err());

        // Out of range
        assert!(schema.validate_input(&serde_json::json!({"x": 15.0})).is_err());

        // Wrong type
        assert!(schema.validate_input(&serde_json::json!({"x": "five"})).is_err());
    }

    #[test]
    fn test_tool_definition() {
        let schema = SkillSchema::new("get_weather", "Get current weather")
            .with_input(ParameterSchema::string("location", "City name"));

        let tool = schema.to_tool_definition();
        assert_eq!(tool["name"], "get_weather");
        assert_eq!(tool["description"], "Get current weather");
        assert!(tool["input_schema"].is_object());
    }
}
