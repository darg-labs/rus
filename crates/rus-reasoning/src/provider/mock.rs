//! Mock LLM provider for testing.

use super::{
    ChatMessage, FinishReason, LlmProvider, LlmRequest, LlmResponse, MessageContent, MessageRole,
    StreamChunk, StreamDelta, TokenUsage,
};
use crate::error::{ReasoningError, ReasoningResult};
use crate::tools::ToolCall;
use async_trait::async_trait;
use parking_lot::Mutex;
use std::collections::VecDeque;
use std::pin::Pin;
use std::sync::Arc;
use tokio_stream::Stream;

/// Mock LLM provider for testing.
pub struct MockProvider {
    /// Queued responses.
    responses: Arc<Mutex<VecDeque<MockResponse>>>,

    /// Default response when queue is empty.
    default_response: Option<String>,

    /// Whether to simulate tool calls.
    simulate_tool_calls: bool,

    /// Tool call responses.
    #[allow(dead_code)]
    tool_responses: Arc<Mutex<Vec<ToolCall>>>,
}

/// A mock response.
#[derive(Debug, Clone)]
pub enum MockResponse {
    /// Text response.
    Text(String),

    /// Tool call response.
    ToolCall(ToolCall),

    /// Multiple tool calls.
    ToolCalls(Vec<ToolCall>),

    /// Error response.
    Error(String),
}

impl MockProvider {
    /// Create a new mock provider.
    pub fn new() -> Self {
        Self {
            responses: Arc::new(Mutex::new(VecDeque::new())),
            default_response: Some("I understand. How can I help?".to_string()),
            simulate_tool_calls: false,
            tool_responses: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// Queue a text response.
    pub fn queue_response(&self, text: impl Into<String>) {
        self.responses
            .lock()
            .push_back(MockResponse::Text(text.into()));
    }

    /// Queue a tool call response.
    pub fn queue_tool_call(&self, call: ToolCall) {
        self.responses
            .lock()
            .push_back(MockResponse::ToolCall(call));
    }

    /// Queue multiple tool calls.
    pub fn queue_tool_calls(&self, calls: Vec<ToolCall>) {
        self.responses
            .lock()
            .push_back(MockResponse::ToolCalls(calls));
    }

    /// Queue an error response.
    pub fn queue_error(&self, error: impl Into<String>) {
        self.responses
            .lock()
            .push_back(MockResponse::Error(error.into()));
    }

    /// Set the default response.
    pub fn with_default_response(mut self, response: impl Into<String>) -> Self {
        self.default_response = Some(response.into());
        self
    }

    /// Enable tool call simulation.
    pub fn with_tool_simulation(mut self) -> Self {
        self.simulate_tool_calls = true;
        self
    }

    /// Get the next response from the queue.
    fn next_response(&self) -> MockResponse {
        self.responses.lock().pop_front().unwrap_or_else(|| {
            MockResponse::Text(
                self.default_response
                    .clone()
                    .unwrap_or_else(|| "No response configured".to_string()),
            )
        })
    }

    /// Build a response from a mock response.
    fn build_response(&self, mock: MockResponse) -> ReasoningResult<LlmResponse> {
        match mock {
            MockResponse::Text(text) => Ok(LlmResponse {
                message: ChatMessage {
                    role: MessageRole::Assistant,
                    content: MessageContent::Text(text.clone()),
                    name: None,
                },
                finish_reason: FinishReason::EndTurn,
                usage: TokenUsage {
                    input_tokens: 10,
                    output_tokens: text.len() / 4,
                },
                model: "mock-model".to_string(),
            }),

            MockResponse::ToolCall(call) => Ok(LlmResponse {
                message: ChatMessage {
                    role: MessageRole::Assistant,
                    content: MessageContent::ToolUse {
                        id: call.id.clone(),
                        name: call.name.clone(),
                        input: call.arguments.clone(),
                    },
                    name: None,
                },
                finish_reason: FinishReason::ToolUse,
                usage: TokenUsage {
                    input_tokens: 10,
                    output_tokens: 20,
                },
                model: "mock-model".to_string(),
            }),

            MockResponse::ToolCalls(calls) => {
                let blocks: Vec<_> = calls
                    .iter()
                    .map(|c| super::types::ContentBlock::ToolUse {
                        id: c.id.clone(),
                        name: c.name.clone(),
                        input: c.arguments.clone(),
                    })
                    .collect();

                Ok(LlmResponse {
                    message: ChatMessage {
                        role: MessageRole::Assistant,
                        content: MessageContent::Blocks(blocks),
                        name: None,
                    },
                    finish_reason: FinishReason::ToolUse,
                    usage: TokenUsage {
                        input_tokens: 10,
                        output_tokens: 30,
                    },
                    model: "mock-model".to_string(),
                })
            }

            MockResponse::Error(msg) => Err(ReasoningError::ProviderError(msg)),
        }
    }
}

impl Default for MockProvider {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl LlmProvider for MockProvider {
    fn name(&self) -> &str {
        "mock"
    }

    fn model(&self) -> &str {
        "mock-model"
    }

    async fn chat(&self, request: LlmRequest) -> ReasoningResult<LlmResponse> {
        // Simulate some latency
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;

        // If tool simulation is enabled and tools are provided, simulate a tool call
        if self.simulate_tool_calls {
            if let Some(ref tools) = request.tools {
                if !tools.is_empty() {
                    // Pick the first tool and simulate a call
                    let tool = &tools[0];
                    let call = ToolCall {
                        id: format!("call_{}", uuid::Uuid::new_v4()),
                        name: tool.name.clone(),
                        arguments: serde_json::json!({}),
                    };
                    return self.build_response(MockResponse::ToolCall(call));
                }
            }
        }

        let mock = self.next_response();
        self.build_response(mock)
    }

    async fn chat_stream(
        &self,
        request: LlmRequest,
    ) -> ReasoningResult<Pin<Box<dyn Stream<Item = ReasoningResult<StreamChunk>> + Send>>> {
        // Get the response first
        let response = self.chat(request).await?;

        // Convert to a stream of chunks
        let text = response.message.text().unwrap_or("").to_string();
        let chunks: Vec<ReasoningResult<StreamChunk>> = text
            .chars()
            .enumerate()
            .map(|(i, c)| {
                Ok(StreamChunk {
                    delta: StreamDelta::Text(c.to_string()),
                    index: i,
                    finish_reason: None,
                })
            })
            .chain(std::iter::once(Ok(StreamChunk {
                delta: StreamDelta::Empty,
                index: text.len(),
                finish_reason: Some(FinishReason::EndTurn),
            })))
            .collect();

        Ok(Box::pin(tokio_stream::iter(chunks)))
    }

    fn max_context_length(&self) -> usize {
        100000
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_mock_provider_default_response() {
        let provider = MockProvider::new();

        let request = LlmRequest {
            messages: vec![ChatMessage::user("Hello")],
            tools: None,
            tool_choice: None,
            max_tokens: None,
            temperature: None,
            system: None,
            stop_sequences: None,
        };

        let response = provider.chat(request).await.unwrap();
        assert!(response.text().is_some());
    }

    #[tokio::test]
    async fn test_mock_provider_queued_response() {
        let provider = MockProvider::new();
        provider.queue_response("Custom response");

        let request = LlmRequest {
            messages: vec![ChatMessage::user("Hello")],
            tools: None,
            tool_choice: None,
            max_tokens: None,
            temperature: None,
            system: None,
            stop_sequences: None,
        };

        let response = provider.chat(request).await.unwrap();
        assert_eq!(response.text(), Some("Custom response"));
    }

    #[tokio::test]
    async fn test_mock_provider_tool_call() {
        let provider = MockProvider::new();
        provider.queue_tool_call(ToolCall {
            id: "call_1".to_string(),
            name: "navigate".to_string(),
            arguments: serde_json::json!({"location": "kitchen"}),
        });

        let request = LlmRequest {
            messages: vec![ChatMessage::user("Go to kitchen")],
            tools: None,
            tool_choice: None,
            max_tokens: None,
            temperature: None,
            system: None,
            stop_sequences: None,
        };

        let response = provider.chat(request).await.unwrap();
        assert!(response.has_tool_calls());
        assert_eq!(response.tool_calls()[0].name, "navigate");
    }

    #[tokio::test]
    async fn test_mock_provider_error() {
        let provider = MockProvider::new();
        provider.queue_error("Simulated error");

        let request = LlmRequest {
            messages: vec![ChatMessage::user("Hello")],
            tools: None,
            tool_choice: None,
            max_tokens: None,
            temperature: None,
            system: None,
            stop_sequences: None,
        };

        let result = provider.chat(request).await;
        assert!(result.is_err());
    }
}
