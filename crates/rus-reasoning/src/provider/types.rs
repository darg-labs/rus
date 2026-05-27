//! Types for LLM provider interactions.

use crate::tools::{ToolCall, ToolDefinition};
use serde::{Deserialize, Serialize};

/// Configuration for an LLM provider.
#[derive(Debug, Clone)]
pub struct LlmConfig {
    /// API key for authentication.
    pub api_key: String,

    /// Model identifier.
    pub model: String,

    /// Base URL for the API.
    pub base_url: Option<String>,

    /// Request timeout in seconds.
    pub timeout_secs: u64,

    /// Maximum retries for failed requests.
    pub max_retries: u32,

    /// Default maximum tokens.
    pub default_max_tokens: usize,

    /// Default temperature.
    pub default_temperature: f32,
}

impl LlmConfig {
    /// Create a new config with API key and model.
    pub fn new(api_key: impl Into<String>, model: impl Into<String>) -> Self {
        Self {
            api_key: api_key.into(),
            model: model.into(),
            base_url: None,
            timeout_secs: 60,
            max_retries: 3,
            default_max_tokens: 4096,
            default_temperature: 0.7,
        }
    }

    /// Set the base URL.
    pub fn with_base_url(mut self, url: impl Into<String>) -> Self {
        self.base_url = Some(url.into());
        self
    }

    /// Set the timeout.
    pub fn with_timeout(mut self, secs: u64) -> Self {
        self.timeout_secs = secs;
        self
    }

    /// Set max retries.
    pub fn with_max_retries(mut self, retries: u32) -> Self {
        self.max_retries = retries;
        self
    }
}

/// Role of a message in the conversation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MessageRole {
    /// System message (instructions).
    System,
    /// User message.
    User,
    /// Assistant response.
    Assistant,
}

impl std::fmt::Display for MessageRole {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MessageRole::System => write!(f, "system"),
            MessageRole::User => write!(f, "user"),
            MessageRole::Assistant => write!(f, "assistant"),
        }
    }
}

/// Content of a chat message.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum MessageContent {
    /// Plain text content.
    Text(String),

    /// Tool use request from assistant.
    ToolUse {
        /// Tool use ID.
        id: String,
        /// Tool name.
        name: String,
        /// Tool input arguments.
        input: serde_json::Value,
    },

    /// Tool result from user.
    ToolResult {
        /// Tool use ID this result corresponds to.
        tool_use_id: String,
        /// Result content.
        content: String,
    },

    /// Multiple content blocks.
    Blocks(Vec<ContentBlock>),
}

impl MessageContent {
    /// Get as text if this is a text message.
    pub fn as_text(&self) -> Option<&str> {
        match self {
            MessageContent::Text(s) => Some(s),
            _ => None,
        }
    }

    /// Extract tool calls if any.
    pub fn tool_calls(&self) -> Vec<ToolCall> {
        match self {
            MessageContent::ToolUse { id, name, input } => {
                vec![ToolCall {
                    id: id.clone(),
                    name: name.clone(),
                    arguments: input.clone(),
                }]
            }
            MessageContent::Blocks(blocks) => {
                blocks
                    .iter()
                    .filter_map(|b| match b {
                        ContentBlock::ToolUse { id, name, input } => Some(ToolCall {
                            id: id.clone(),
                            name: name.clone(),
                            arguments: input.clone(),
                        }),
                        _ => None,
                    })
                    .collect()
            }
            _ => Vec::new(),
        }
    }
}

/// A content block within a message.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ContentBlock {
    /// Text content.
    Text { text: String },

    /// Tool use request.
    ToolUse {
        id: String,
        name: String,
        input: serde_json::Value,
    },

    /// Tool result.
    ToolResult {
        tool_use_id: String,
        content: String,
    },
}

/// A chat message.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatMessage {
    /// Message role.
    pub role: MessageRole,

    /// Message content.
    pub content: MessageContent,

    /// Optional name for the participant.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

impl ChatMessage {
    /// Create a user message.
    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: MessageRole::User,
            content: MessageContent::Text(content.into()),
            name: None,
        }
    }

    /// Create an assistant message.
    pub fn assistant(content: impl Into<String>) -> Self {
        Self {
            role: MessageRole::Assistant,
            content: MessageContent::Text(content.into()),
            name: None,
        }
    }

    /// Create a system message.
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: MessageRole::System,
            content: MessageContent::Text(content.into()),
            name: None,
        }
    }

    /// Create a tool result message.
    pub fn tool_result(tool_use_id: impl Into<String>, content: impl Into<String>) -> Self {
        Self {
            role: MessageRole::User,
            content: MessageContent::ToolResult {
                tool_use_id: tool_use_id.into(),
                content: content.into(),
            },
            name: None,
        }
    }

    /// Get text content if available.
    pub fn text(&self) -> Option<&str> {
        self.content.as_text()
    }
}

/// Tool choice mode.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ToolChoice {
    /// Let the model decide.
    Auto,
    /// Force the model to use a tool.
    Any,
    /// Force a specific tool.
    Tool { name: String },
    /// Disable tool use.
    None,
}

/// Request to an LLM provider.
#[derive(Debug, Clone)]
pub struct LlmRequest {
    /// Messages in the conversation.
    pub messages: Vec<ChatMessage>,

    /// Available tools.
    pub tools: Option<Vec<ToolDefinition>>,

    /// Tool choice mode.
    pub tool_choice: Option<ToolChoice>,

    /// Maximum tokens to generate.
    pub max_tokens: Option<usize>,

    /// Temperature for sampling.
    pub temperature: Option<f32>,

    /// System prompt.
    pub system: Option<String>,

    /// Stop sequences.
    pub stop_sequences: Option<Vec<String>>,
}

/// Response from an LLM provider.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LlmResponse {
    /// Generated message.
    pub message: ChatMessage,

    /// Finish reason.
    pub finish_reason: FinishReason,

    /// Token usage.
    pub usage: TokenUsage,

    /// Model used.
    pub model: String,
}

impl LlmResponse {
    /// Get the text response if available.
    pub fn text(&self) -> Option<&str> {
        self.message.text()
    }

    /// Get tool calls from the response.
    pub fn tool_calls(&self) -> Vec<ToolCall> {
        self.message.content.tool_calls()
    }

    /// Check if the response contains tool calls.
    pub fn has_tool_calls(&self) -> bool {
        !self.tool_calls().is_empty()
    }
}

/// Reason the model stopped generating.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FinishReason {
    /// Normal end of response.
    EndTurn,
    /// Hit max tokens.
    MaxTokens,
    /// Stop sequence hit.
    StopSequence,
    /// Tool use requested.
    ToolUse,
    /// Content was filtered.
    ContentFilter,
}

/// Token usage statistics.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TokenUsage {
    /// Input tokens.
    pub input_tokens: usize,
    /// Output tokens.
    pub output_tokens: usize,
}

impl TokenUsage {
    /// Total tokens.
    pub fn total(&self) -> usize {
        self.input_tokens + self.output_tokens
    }
}

/// Chat completion response (alias for LlmResponse).
pub type ChatCompletion = LlmResponse;

/// Chunk from a streaming response.
#[derive(Debug, Clone)]
pub struct StreamChunk {
    /// Delta content.
    pub delta: StreamDelta,

    /// Index of this chunk.
    pub index: usize,

    /// Finish reason if this is the final chunk.
    pub finish_reason: Option<FinishReason>,
}

/// Delta content in a stream chunk.
#[derive(Debug, Clone)]
pub enum StreamDelta {
    /// Text delta.
    Text(String),

    /// Tool use start.
    ToolUseStart { id: String, name: String },

    /// Tool use input delta.
    ToolUseInput { id: String, input_delta: String },

    /// Empty delta (heartbeat).
    Empty,
}

impl StreamDelta {
    /// Get text if this is a text delta.
    pub fn text(&self) -> Option<&str> {
        match self {
            StreamDelta::Text(s) => Some(s),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_chat_message_creation() {
        let msg = ChatMessage::user("Hello");
        assert_eq!(msg.role, MessageRole::User);
        assert_eq!(msg.text(), Some("Hello"));
    }

    #[test]
    fn test_tool_call_extraction() {
        let content = MessageContent::ToolUse {
            id: "call_1".to_string(),
            name: "navigate".to_string(),
            input: serde_json::json!({"location": "kitchen"}),
        };

        let calls = content.tool_calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].name, "navigate");
    }

    #[test]
    fn test_llm_config() {
        let config = LlmConfig::new("sk-test", "claude-3-opus")
            .with_timeout(120)
            .with_max_retries(5);

        assert_eq!(config.timeout_secs, 120);
        assert_eq!(config.max_retries, 5);
    }

    #[test]
    fn test_token_usage() {
        let usage = TokenUsage {
            input_tokens: 100,
            output_tokens: 50,
        };
        assert_eq!(usage.total(), 150);
    }
}
