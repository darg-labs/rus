//! Anthropic Claude API provider.

use super::{
    ChatMessage, ContentBlock, FinishReason, LlmConfig, LlmProvider, LlmRequest, LlmResponse,
    MessageContent, MessageRole, StreamChunk, TokenUsage, ToolChoice,
};
use crate::error::{ReasoningError, ReasoningResult};
use async_trait::async_trait;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::pin::Pin;
use std::time::Duration;
use tokio_stream::Stream;
use tracing::debug;

/// Anthropic Claude API provider.
pub struct AnthropicProvider {
    /// HTTP client.
    client: Client,

    /// Configuration.
    config: LlmConfig,
}

impl AnthropicProvider {
    /// Create a new Anthropic provider.
    pub fn new(config: LlmConfig) -> ReasoningResult<Self> {
        let client = Client::builder()
            .timeout(Duration::from_secs(config.timeout_secs))
            .build()
            .map_err(|e| ReasoningError::ConfigError(e.to_string()))?;

        Ok(Self { client, config })
    }

    /// Create from API key with default model.
    pub fn from_api_key(api_key: impl Into<String>) -> ReasoningResult<Self> {
        let config = LlmConfig::new(api_key, "claude-sonnet-4-20250514");
        Self::new(config)
    }

    /// Get the API base URL.
    fn base_url(&self) -> &str {
        self.config
            .base_url
            .as_deref()
            .unwrap_or("https://api.anthropic.com")
    }

    /// Convert our request to Anthropic format.
    fn to_api_request(&self, request: &LlmRequest) -> AnthropicRequest {
        let messages: Vec<AnthropicMessage> = request
            .messages
            .iter()
            .filter(|m| m.role != MessageRole::System)
            .map(|m| AnthropicMessage {
                role: match m.role {
                    MessageRole::User => "user".to_string(),
                    MessageRole::Assistant => "assistant".to_string(),
                    MessageRole::System => "user".to_string(), // Filtered above
                },
                content: self.convert_content(&m.content),
            })
            .collect();

        let tools: Option<Vec<AnthropicTool>> = request.tools.as_ref().map(|tools| {
            tools
                .iter()
                .map(|t| AnthropicTool {
                    name: t.name.clone(),
                    description: t.description.clone(),
                    input_schema: t.parameters.clone(),
                })
                .collect()
        });

        let tool_choice = request.tool_choice.as_ref().map(|tc| match tc {
            ToolChoice::Auto => AnthropicToolChoice::Auto,
            ToolChoice::Any => AnthropicToolChoice::Any,
            ToolChoice::Tool { name } => AnthropicToolChoice::Tool { name: name.clone() },
            ToolChoice::None => AnthropicToolChoice::Auto, // Anthropic doesn't have none
        });

        AnthropicRequest {
            model: self.config.model.clone(),
            messages,
            max_tokens: request.max_tokens.unwrap_or(self.config.default_max_tokens),
            temperature: request
                .temperature
                .or(Some(self.config.default_temperature)),
            system: request.system.clone(),
            tools,
            tool_choice,
            stop_sequences: request.stop_sequences.clone(),
            stream: false,
        }
    }

    /// Convert message content to Anthropic format.
    fn convert_content(&self, content: &MessageContent) -> AnthropicContent {
        match content {
            MessageContent::Text(text) => AnthropicContent::Text(text.clone()),

            MessageContent::ToolUse { id, name, input } => {
                AnthropicContent::Blocks(vec![AnthropicContentBlock::ToolUse {
                    id: id.clone(),
                    name: name.clone(),
                    input: input.clone(),
                }])
            }

            MessageContent::ToolResult {
                tool_use_id,
                content,
            } => AnthropicContent::Blocks(vec![AnthropicContentBlock::ToolResult {
                tool_use_id: tool_use_id.clone(),
                content: content.clone(),
            }]),

            MessageContent::Blocks(blocks) => {
                let api_blocks: Vec<AnthropicContentBlock> = blocks
                    .iter()
                    .map(|b| match b {
                        ContentBlock::Text { text } => {
                            AnthropicContentBlock::Text { text: text.clone() }
                        }
                        ContentBlock::ToolUse { id, name, input } => {
                            AnthropicContentBlock::ToolUse {
                                id: id.clone(),
                                name: name.clone(),
                                input: input.clone(),
                            }
                        }
                        ContentBlock::ToolResult {
                            tool_use_id,
                            content,
                        } => AnthropicContentBlock::ToolResult {
                            tool_use_id: tool_use_id.clone(),
                            content: content.clone(),
                        },
                    })
                    .collect();
                AnthropicContent::Blocks(api_blocks)
            }
        }
    }

    /// Convert Anthropic response to our format.
    #[allow(clippy::wrong_self_convention)]
    fn from_api_response(&self, response: AnthropicResponse) -> LlmResponse {
        let content = self.convert_response_content(&response.content);

        let finish_reason = match response.stop_reason.as_deref() {
            Some("end_turn") => FinishReason::EndTurn,
            Some("max_tokens") => FinishReason::MaxTokens,
            Some("stop_sequence") => FinishReason::StopSequence,
            Some("tool_use") => FinishReason::ToolUse,
            _ => FinishReason::EndTurn,
        };

        LlmResponse {
            message: ChatMessage {
                role: MessageRole::Assistant,
                content,
                name: None,
            },
            finish_reason,
            usage: TokenUsage {
                input_tokens: response.usage.input_tokens,
                output_tokens: response.usage.output_tokens,
            },
            model: response.model,
        }
    }

    /// Convert response content from Anthropic format.
    fn convert_response_content(&self, content: &[AnthropicContentBlock]) -> MessageContent {
        if content.len() == 1 {
            match &content[0] {
                AnthropicContentBlock::Text { text } => MessageContent::Text(text.clone()),
                AnthropicContentBlock::ToolUse { id, name, input } => MessageContent::ToolUse {
                    id: id.clone(),
                    name: name.clone(),
                    input: input.clone(),
                },
                AnthropicContentBlock::ToolResult {
                    tool_use_id,
                    content,
                } => MessageContent::ToolResult {
                    tool_use_id: tool_use_id.clone(),
                    content: content.clone(),
                },
            }
        } else {
            let blocks: Vec<ContentBlock> = content
                .iter()
                .map(|b| match b {
                    AnthropicContentBlock::Text { text } => {
                        ContentBlock::Text { text: text.clone() }
                    }
                    AnthropicContentBlock::ToolUse { id, name, input } => ContentBlock::ToolUse {
                        id: id.clone(),
                        name: name.clone(),
                        input: input.clone(),
                    },
                    AnthropicContentBlock::ToolResult {
                        tool_use_id,
                        content,
                    } => ContentBlock::ToolResult {
                        tool_use_id: tool_use_id.clone(),
                        content: content.clone(),
                    },
                })
                .collect();
            MessageContent::Blocks(blocks)
        }
    }
}

#[async_trait]
impl LlmProvider for AnthropicProvider {
    fn name(&self) -> &str {
        "anthropic"
    }

    fn model(&self) -> &str {
        &self.config.model
    }

    async fn chat(&self, request: LlmRequest) -> ReasoningResult<LlmResponse> {
        let api_request = self.to_api_request(&request);

        debug!(
            model = %api_request.model,
            messages = api_request.messages.len(),
            "Sending request to Anthropic"
        );

        let response = self
            .client
            .post(format!("{}/v1/messages", self.base_url()))
            .header("x-api-key", &self.config.api_key)
            .header("anthropic-version", "2023-06-01")
            .header("content-type", "application/json")
            .json(&api_request)
            .send()
            .await?;

        let status = response.status();

        if !status.is_success() {
            let error_body = response.text().await.unwrap_or_default();

            return match status.as_u16() {
                401 => Err(ReasoningError::AuthenticationFailed(error_body)),
                429 => {
                    // Parse retry-after if available
                    Err(ReasoningError::RateLimited {
                        retry_after_secs: 60,
                    })
                }
                400 => Err(ReasoningError::InvalidRequest(error_body)),
                _ => Err(ReasoningError::ProviderError(format!(
                    "HTTP {}: {}",
                    status, error_body
                ))),
            };
        }

        let api_response: AnthropicResponse = response.json().await?;
        Ok(self.from_api_response(api_response))
    }

    async fn chat_stream(
        &self,
        request: LlmRequest,
    ) -> ReasoningResult<Pin<Box<dyn Stream<Item = ReasoningResult<StreamChunk>> + Send>>> {
        let mut api_request = self.to_api_request(&request);
        api_request.stream = true;

        let response = self
            .client
            .post(format!("{}/v1/messages", self.base_url()))
            .header("x-api-key", &self.config.api_key)
            .header("anthropic-version", "2023-06-01")
            .header("content-type", "application/json")
            .json(&api_request)
            .send()
            .await?;

        let status = response.status();
        if !status.is_success() {
            let error_body = response.text().await.unwrap_or_default();
            return Err(ReasoningError::ProviderError(format!(
                "HTTP {}: {}",
                status, error_body
            )));
        }

        // For now, return an error indicating streaming not fully implemented
        // A full implementation would parse SSE events
        Err(ReasoningError::Internal(
            "Streaming not yet fully implemented".to_string(),
        ))
    }

    fn max_context_length(&self) -> usize {
        // Claude 3 models have 200k context
        200000
    }

    fn estimate_tokens(&self, text: &str) -> usize {
        // Claude uses roughly 3.5 chars per token
        (text.len() as f32 / 3.5) as usize
    }
}

// Anthropic API types

#[derive(Debug, Serialize)]
struct AnthropicRequest {
    model: String,
    messages: Vec<AnthropicMessage>,
    max_tokens: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    system: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tools: Option<Vec<AnthropicTool>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_choice: Option<AnthropicToolChoice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stop_sequences: Option<Vec<String>>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    stream: bool,
}

#[derive(Debug, Serialize)]
struct AnthropicMessage {
    role: String,
    content: AnthropicContent,
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
enum AnthropicContent {
    Text(String),
    Blocks(Vec<AnthropicContentBlock>),
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum AnthropicContentBlock {
    Text {
        text: String,
    },
    ToolUse {
        id: String,
        name: String,
        input: serde_json::Value,
    },
    ToolResult {
        tool_use_id: String,
        content: String,
    },
}

#[derive(Debug, Serialize)]
struct AnthropicTool {
    name: String,
    description: String,
    input_schema: serde_json::Value,
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum AnthropicToolChoice {
    Auto,
    Any,
    Tool { name: String },
}

#[derive(Debug, Deserialize)]
struct AnthropicResponse {
    #[allow(dead_code)]
    id: String,
    model: String,
    content: Vec<AnthropicContentBlock>,
    stop_reason: Option<String>,
    usage: AnthropicUsage,
}

#[derive(Debug, Deserialize)]
struct AnthropicUsage {
    input_tokens: usize,
    output_tokens: usize,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::ToolDefinition;

    #[test]
    fn test_config_creation() {
        let config = LlmConfig::new("test-key", "claude-3-opus");
        assert_eq!(config.model, "claude-3-opus");
    }

    #[test]
    fn test_request_conversion() {
        let config = LlmConfig::new("test-key", "claude-3-opus");
        let provider = AnthropicProvider::new(config).unwrap();

        let request = LlmRequest {
            messages: vec![ChatMessage::user("Hello")],
            tools: Some(vec![ToolDefinition {
                name: "test".to_string(),
                description: "A test tool".to_string(),
                parameters: serde_json::json!({"type": "object"}),
            }]),
            tool_choice: Some(ToolChoice::Auto),
            max_tokens: Some(1024),
            temperature: Some(0.5),
            system: Some("You are helpful".to_string()),
            stop_sequences: None,
        };

        let api_request = provider.to_api_request(&request);
        assert_eq!(api_request.model, "claude-3-opus");
        assert_eq!(api_request.max_tokens, 1024);
        assert!(api_request.tools.is_some());
    }
}
