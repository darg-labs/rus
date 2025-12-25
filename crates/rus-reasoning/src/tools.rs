//! Tool calling support for LLM function calling.
//!
//! Bridges between LLM tool calls and the skill system.

use crate::error::{ReasoningError, ReasoningResult};
use rus_skills::types::ExecutionOptions;
use rus_skills::{SkillManager, SkillSchema};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tracing::{debug, info, warn};

/// Definition of a tool that can be called by the LLM.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolDefinition {
    /// Tool name (must match skill name).
    pub name: String,

    /// Human-readable description.
    pub description: String,

    /// JSON Schema for the tool parameters.
    pub parameters: serde_json::Value,
}

impl ToolDefinition {
    /// Create a new tool definition.
    pub fn new(
        name: impl Into<String>,
        description: impl Into<String>,
        parameters: serde_json::Value,
    ) -> Self {
        Self {
            name: name.into(),
            description: description.into(),
            parameters,
        }
    }

    /// Create from a skill schema.
    pub fn from_skill_schema(schema: &SkillSchema) -> Self {
        Self {
            name: schema.name.clone(),
            description: schema.description.clone(),
            parameters: schema.to_json_schema(),
        }
    }
}

/// A tool call from the LLM.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCall {
    /// Unique ID for this tool call.
    pub id: String,

    /// Tool name.
    pub name: String,

    /// Arguments as JSON.
    pub arguments: serde_json::Value,
}

impl ToolCall {
    /// Create a new tool call.
    pub fn new(
        id: impl Into<String>,
        name: impl Into<String>,
        arguments: serde_json::Value,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            arguments,
        }
    }

    /// Validate arguments against a schema.
    pub fn validate(&self, schema: &ToolDefinition) -> ReasoningResult<()> {
        // Basic validation - check required fields exist
        if let Some(properties) = schema.parameters.get("properties") {
            if let Some(required) = schema.parameters.get("required") {
                if let Some(required_arr) = required.as_array() {
                    for req in required_arr {
                        if let Some(field_name) = req.as_str() {
                            if self.arguments.get(field_name).is_none() {
                                return Err(ReasoningError::InvalidToolArguments {
                                    tool_name: self.name.clone(),
                                    reason: format!("Missing required field: {}", field_name),
                                });
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

/// Result of a tool execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolResult {
    /// Tool call ID this result corresponds to.
    pub tool_use_id: String,

    /// Result content.
    pub content: String,

    /// Whether the execution was successful.
    pub success: bool,

    /// Error message if failed.
    pub error: Option<String>,
}

impl ToolResult {
    /// Create a successful result.
    pub fn success(tool_use_id: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            tool_use_id: tool_use_id.into(),
            content: content.into(),
            success: true,
            error: None,
        }
    }

    /// Create a failed result.
    pub fn failure(
        tool_use_id: impl Into<String>,
        error: impl Into<String>,
    ) -> Self {
        let error_msg = error.into();
        Self {
            tool_use_id: tool_use_id.into(),
            content: format!("Error: {}", error_msg),
            success: false,
            error: Some(error_msg),
        }
    }

    /// Create from a skill result.
    pub fn from_skill_result(
        tool_use_id: impl Into<String>,
        result: Result<serde_json::Value, rus_skills::SkillError>,
    ) -> Self {
        match result {
            Ok(value) => {
                let content = serde_json::to_string_pretty(&value)
                    .unwrap_or_else(|_| value.to_string());
                Self::success(tool_use_id, content)
            }
            Err(e) => Self::failure(tool_use_id, e.to_string()),
        }
    }
}

/// Registry of available tools.
#[derive(Debug, Clone)]
pub struct ToolRegistry {
    /// Registered tools.
    tools: Vec<ToolDefinition>,
}

impl ToolRegistry {
    /// Create a new empty registry.
    pub fn new() -> Self {
        Self { tools: Vec::new() }
    }

    /// Create from a skill manager.
    pub fn from_skill_manager(manager: &SkillManager) -> Self {
        let tools = manager
            .list_schemas()
            .iter()
            .map(|schema| ToolDefinition::from_skill_schema(schema))
            .collect();

        Self { tools }
    }

    /// Register a tool.
    pub fn register(&mut self, tool: ToolDefinition) {
        // Remove existing tool with same name
        self.tools.retain(|t| t.name != tool.name);
        self.tools.push(tool);
    }

    /// Get a tool by name.
    pub fn get(&self, name: &str) -> Option<&ToolDefinition> {
        self.tools.iter().find(|t| t.name == name)
    }

    /// Get all tools.
    pub fn all(&self) -> &[ToolDefinition] {
        &self.tools
    }

    /// Get tools matching a filter.
    pub fn filter<F>(&self, predicate: F) -> Vec<&ToolDefinition>
    where
        F: Fn(&ToolDefinition) -> bool,
    {
        self.tools.iter().filter(|t| predicate(t)).collect()
    }

    /// Get tools by names.
    pub fn by_names(&self, names: &[&str]) -> Vec<&ToolDefinition> {
        self.tools
            .iter()
            .filter(|t| names.contains(&t.name.as_str()))
            .collect()
    }

    /// Check if a tool exists.
    pub fn contains(&self, name: &str) -> bool {
        self.tools.iter().any(|t| t.name == name)
    }

    /// Get the number of tools.
    pub fn len(&self) -> usize {
        self.tools.len()
    }

    /// Check if empty.
    pub fn is_empty(&self) -> bool {
        self.tools.is_empty()
    }
}

impl Default for ToolRegistry {
    fn default() -> Self {
        Self::new()
    }
}

/// Executor for tool calls.
pub struct ToolExecutor {
    /// Skill manager for execution.
    skill_manager: Arc<SkillManager>,

    /// Tool registry.
    registry: ToolRegistry,
}

impl ToolExecutor {
    /// Create a new tool executor.
    pub fn new(skill_manager: Arc<SkillManager>) -> Self {
        let registry = ToolRegistry::from_skill_manager(&skill_manager);
        Self {
            skill_manager,
            registry,
        }
    }

    /// Get the tool registry.
    pub fn registry(&self) -> &ToolRegistry {
        &self.registry
    }

    /// Get tool definitions for LLM.
    pub fn get_tools(&self) -> Vec<ToolDefinition> {
        self.registry.all().to_vec()
    }

    /// Execute a tool call.
    pub async fn execute(&self, call: &ToolCall) -> ToolResult {
        info!(tool = %call.name, id = %call.id, "Executing tool call");

        // Check if tool exists
        if !self.registry.contains(&call.name) {
            warn!(tool = %call.name, "Tool not found");
            return ToolResult::failure(&call.id, format!("Tool not found: {}", call.name));
        }

        // Validate arguments
        if let Some(tool) = self.registry.get(&call.name) {
            if let Err(e) = call.validate(tool) {
                warn!(tool = %call.name, error = %e, "Invalid tool arguments");
                return ToolResult::failure(&call.id, e.to_string());
            }
        }

        // Execute the skill
        debug!(tool = %call.name, args = ?call.arguments, "Invoking skill");

        let options = ExecutionOptions::default();

        match self
            .skill_manager
            .invoke(&call.name, call.arguments.clone(), options)
            .await
        {
            Ok(handle) => {
                // Wait for result
                match handle.wait().await {
                    Ok(result) => {
                        info!(tool = %call.name, "Tool execution succeeded");
                        ToolResult::from_skill_result(&call.id, Ok(result))
                    }
                    Err(e) => {
                        warn!(tool = %call.name, error = %e, "Tool execution failed");
                        ToolResult::from_skill_result(&call.id, Err(e))
                    }
                }
            }
            Err(e) => {
                warn!(tool = %call.name, error = %e, "Failed to invoke skill");
                ToolResult::failure(&call.id, e.to_string())
            }
        }
    }

    /// Execute multiple tool calls in parallel.
    pub async fn execute_all(&self, calls: &[ToolCall]) -> Vec<ToolResult> {
        let futures: Vec<_> = calls.iter().map(|call| self.execute(call)).collect();
        futures::future::join_all(futures).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tool_definition() {
        let tool = ToolDefinition::new(
            "navigate_to",
            "Navigate to a location",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "location": {"type": "string"}
                },
                "required": ["location"]
            }),
        );

        assert_eq!(tool.name, "navigate_to");
    }

    #[test]
    fn test_tool_call_validation() {
        let tool = ToolDefinition::new(
            "test",
            "Test tool",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "required_field": {"type": "string"}
                },
                "required": ["required_field"]
            }),
        );

        // Valid call
        let valid_call = ToolCall::new(
            "1",
            "test",
            serde_json::json!({"required_field": "value"}),
        );
        assert!(valid_call.validate(&tool).is_ok());

        // Invalid call - missing required field
        let invalid_call = ToolCall::new("2", "test", serde_json::json!({}));
        assert!(invalid_call.validate(&tool).is_err());
    }

    #[test]
    fn test_tool_result() {
        let success = ToolResult::success("call_1", "Result data");
        assert!(success.success);
        assert!(success.error.is_none());

        let failure = ToolResult::failure("call_2", "Something went wrong");
        assert!(!failure.success);
        assert!(failure.error.is_some());
    }

    #[test]
    fn test_tool_registry() {
        let mut registry = ToolRegistry::new();

        registry.register(ToolDefinition::new(
            "tool1",
            "First tool",
            serde_json::json!({}),
        ));
        registry.register(ToolDefinition::new(
            "tool2",
            "Second tool",
            serde_json::json!({}),
        ));

        assert_eq!(registry.len(), 2);
        assert!(registry.contains("tool1"));
        assert!(!registry.contains("tool3"));
        assert!(registry.get("tool1").is_some());
    }
}
