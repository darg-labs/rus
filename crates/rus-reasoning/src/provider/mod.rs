//! LLM provider abstraction and implementations.
//!
//! Provides a unified interface for different LLM backends.

mod anthropic;
mod caching;
mod mock;
mod ollama;
mod types;

pub use anthropic::AnthropicProvider;
pub use caching::{CacheMode, CachingProvider};
pub use mock::MockProvider;
pub use ollama::{OllamaProvider, DEFAULT_OLLAMA_BASE_URL, DEFAULT_OLLAMA_MODEL};
pub use types::*;

use crate::error::ReasoningResult;
use crate::tools::ToolDefinition;
use async_trait::async_trait;
use std::pin::Pin;
use tokio_stream::Stream;

/// Trait for LLM providers.
#[async_trait]
pub trait LlmProvider: Send + Sync {
    /// Get the provider name.
    fn name(&self) -> &str;

    /// Get the model being used.
    fn model(&self) -> &str;

    /// Send a chat completion request.
    async fn chat(&self, request: LlmRequest) -> ReasoningResult<LlmResponse>;

    /// Send a streaming chat completion request.
    async fn chat_stream(
        &self,
        request: LlmRequest,
    ) -> ReasoningResult<Pin<Box<dyn Stream<Item = ReasoningResult<StreamChunk>> + Send>>>;

    /// Check if the provider supports tool/function calling.
    fn supports_tools(&self) -> bool {
        true
    }

    /// Check if the provider supports streaming.
    fn supports_streaming(&self) -> bool {
        true
    }

    /// Get the maximum context length.
    fn max_context_length(&self) -> usize {
        128000 // Default to 128k
    }

    /// Estimate token count for text.
    fn estimate_tokens(&self, text: &str) -> usize {
        // Rough estimate: ~4 chars per token
        text.len() / 4
    }
}

/// Builder for creating LLM requests.
#[derive(Debug, Clone)]
pub struct LlmRequestBuilder {
    messages: Vec<ChatMessage>,
    tools: Vec<ToolDefinition>,
    tool_choice: Option<ToolChoice>,
    max_tokens: Option<usize>,
    temperature: Option<f32>,
    system: Option<String>,
    stop_sequences: Vec<String>,
}

impl LlmRequestBuilder {
    /// Create a new request builder.
    pub fn new() -> Self {
        Self {
            messages: Vec::new(),
            tools: Vec::new(),
            tool_choice: None,
            max_tokens: None,
            temperature: None,
            system: None,
            stop_sequences: Vec::new(),
        }
    }

    /// Add a system message.
    pub fn system(mut self, content: impl Into<String>) -> Self {
        self.system = Some(content.into());
        self
    }

    /// Add a user message.
    pub fn user(mut self, content: impl Into<String>) -> Self {
        self.messages.push(ChatMessage {
            role: MessageRole::User,
            content: MessageContent::Text(content.into()),
            name: None,
        });
        self
    }

    /// Add an assistant message.
    pub fn assistant(mut self, content: impl Into<String>) -> Self {
        self.messages.push(ChatMessage {
            role: MessageRole::Assistant,
            content: MessageContent::Text(content.into()),
            name: None,
        });
        self
    }

    /// Add a tool result message.
    pub fn tool_result(
        mut self,
        tool_use_id: impl Into<String>,
        result: impl Into<String>,
    ) -> Self {
        self.messages.push(ChatMessage {
            role: MessageRole::User,
            content: MessageContent::ToolResult {
                tool_use_id: tool_use_id.into(),
                content: result.into(),
            },
            name: None,
        });
        self
    }

    /// Add a message.
    pub fn message(mut self, message: ChatMessage) -> Self {
        self.messages.push(message);
        self
    }

    /// Add messages.
    pub fn messages(mut self, messages: Vec<ChatMessage>) -> Self {
        self.messages.extend(messages);
        self
    }

    /// Add a tool definition.
    pub fn tool(mut self, tool: ToolDefinition) -> Self {
        self.tools.push(tool);
        self
    }

    /// Add tool definitions.
    pub fn tools(mut self, tools: Vec<ToolDefinition>) -> Self {
        self.tools.extend(tools);
        self
    }

    /// Set tool choice.
    pub fn tool_choice(mut self, choice: ToolChoice) -> Self {
        self.tool_choice = Some(choice);
        self
    }

    /// Set maximum tokens.
    pub fn max_tokens(mut self, max: usize) -> Self {
        self.max_tokens = Some(max);
        self
    }

    /// Set temperature.
    pub fn temperature(mut self, temp: f32) -> Self {
        self.temperature = Some(temp);
        self
    }

    /// Add a stop sequence.
    pub fn stop(mut self, sequence: impl Into<String>) -> Self {
        self.stop_sequences.push(sequence.into());
        self
    }

    /// Build the request.
    pub fn build(self) -> LlmRequest {
        LlmRequest {
            messages: self.messages,
            tools: if self.tools.is_empty() {
                None
            } else {
                Some(self.tools)
            },
            tool_choice: self.tool_choice,
            max_tokens: self.max_tokens,
            temperature: self.temperature,
            system: self.system,
            stop_sequences: if self.stop_sequences.is_empty() {
                None
            } else {
                Some(self.stop_sequences)
            },
        }
    }
}

impl Default for LlmRequestBuilder {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_request_builder() {
        let request = LlmRequestBuilder::new()
            .system("You are a helpful robot assistant.")
            .user("Navigate to the kitchen")
            .max_tokens(1024)
            .temperature(0.7)
            .build();

        assert!(request.system.is_some());
        assert_eq!(request.messages.len(), 1);
        assert_eq!(request.max_tokens, Some(1024));
        assert_eq!(request.temperature, Some(0.7));
    }

    #[test]
    fn test_request_with_tools() {
        let tool = ToolDefinition {
            name: "navigate_to".to_string(),
            description: "Navigate to a location".to_string(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "location": {"type": "string"}
                }
            }),
        };

        let request = LlmRequestBuilder::new()
            .user("Go to kitchen")
            .tool(tool)
            .tool_choice(ToolChoice::Auto)
            .build();

        assert!(request.tools.is_some());
        assert_eq!(request.tools.as_ref().unwrap().len(), 1);
    }
}
