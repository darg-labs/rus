//! Ollama Cloud provider (OpenAI-compatible API).
//!
//! Talks to Ollama's OpenAI-compatible endpoint at `{base}/v1/chat/completions`
//! with `Authorization: Bearer <key>`. Works against either Ollama Cloud
//! (`https://ollama.com`, key required) or a signed-in local daemon
//! (`http://localhost:11434`, no key needed).
//!
//! Standard model for the research pipeline: `gpt-oss:120b` (open-weight,
//! tool-calling, structured output). Configure via env: `OLLAMA_BASE_URL`,
//! `OLLAMA_API_KEY`, `OLLAMA_MODEL`.

use super::{
    ChatMessage, ContentBlock, FinishReason, LlmConfig, LlmProvider, LlmRequest, LlmResponse,
    MessageContent, MessageRole, StreamChunk, StreamDelta, TokenUsage, ToolChoice,
};
use crate::error::{ReasoningError, ReasoningResult};
use async_trait::async_trait;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::pin::Pin;
use std::time::Duration;
use tokio_stream::Stream;
use tracing::{debug, warn};

/// Default Ollama Cloud base URL.
pub const DEFAULT_OLLAMA_BASE_URL: &str = "https://ollama.com";
/// Default model for the research pipeline.
pub const DEFAULT_OLLAMA_MODEL: &str = "gpt-oss:120b";

/// Ollama Cloud provider over the OpenAI-compatible API.
pub struct OllamaProvider {
    client: Client,
    config: LlmConfig,
}

impl OllamaProvider {
    /// Create a new Ollama provider.
    pub fn new(config: LlmConfig) -> ReasoningResult<Self> {
        let client = Client::builder()
            .timeout(Duration::from_secs(config.timeout_secs))
            .build()
            .map_err(|e| ReasoningError::ConfigError(e.to_string()))?;
        Ok(Self { client, config })
    }

    /// Build from environment: `OLLAMA_BASE_URL`, `OLLAMA_API_KEY`, `OLLAMA_MODEL`.
    ///
    /// Defaults to Ollama Cloud (`https://ollama.com`) and `gpt-oss:120b`.
    /// The API key may be empty when targeting a signed-in local daemon.
    pub fn from_env() -> ReasoningResult<Self> {
        let base_url = std::env::var("OLLAMA_BASE_URL")
            .unwrap_or_else(|_| DEFAULT_OLLAMA_BASE_URL.to_string());
        let api_key = std::env::var("OLLAMA_API_KEY").unwrap_or_default();
        let model =
            std::env::var("OLLAMA_MODEL").unwrap_or_else(|_| DEFAULT_OLLAMA_MODEL.to_string());

        // Reasoning models (gpt-oss) spend completion tokens on hidden thinking,
        // so default to a generous token budget and a long timeout for big models.
        let config = LlmConfig::new(api_key, model)
            .with_base_url(base_url)
            .with_timeout(300)
            .with_max_retries(5);
        Self::new(config)
    }

    /// Build for a given model from environment, overriding `OLLAMA_MODEL`.
    pub fn from_env_with_model(model: impl Into<String>) -> ReasoningResult<Self> {
        let mut provider = Self::from_env()?;
        provider.config.model = model.into();
        Ok(provider)
    }

    fn base_url(&self) -> &str {
        self.config
            .base_url
            .as_deref()
            .unwrap_or(DEFAULT_OLLAMA_BASE_URL)
    }

    /// Convert our request into the OpenAI chat-completions wire format.
    fn to_api_request(&self, request: &LlmRequest) -> OpenAiRequest {
        let mut messages: Vec<OpenAiMessage> = Vec::with_capacity(request.messages.len() + 1);

        // System prompt becomes a leading system message.
        if let Some(system) = &request.system {
            messages.push(OpenAiMessage::system(system.clone()));
        }

        for m in &request.messages {
            messages.extend(Self::convert_message(m));
        }

        let tools = request.tools.as_ref().map(|tools| {
            tools
                .iter()
                .map(|t| OpenAiTool {
                    kind: "function".to_string(),
                    function: OpenAiFunctionDef {
                        name: t.name.clone(),
                        description: t.description.clone(),
                        parameters: t.parameters.clone(),
                    },
                })
                .collect()
        });

        let tool_choice = request.tool_choice.as_ref().map(|tc| match tc {
            ToolChoice::Auto => serde_json::json!("auto"),
            ToolChoice::Any => serde_json::json!("required"),
            ToolChoice::None => serde_json::json!("none"),
            ToolChoice::Tool { name } => serde_json::json!({
                "type": "function",
                "function": { "name": name }
            }),
        });

        OpenAiRequest {
            model: self.config.model.clone(),
            messages,
            max_tokens: Some(request.max_tokens.unwrap_or(self.config.default_max_tokens)),
            temperature: request
                .temperature
                .or(Some(self.config.default_temperature)),
            tools,
            tool_choice,
            stop: request.stop_sequences.clone(),
            stream: false,
        }
    }

    /// Convert one of our messages into one or more OpenAI messages.
    fn convert_message(m: &ChatMessage) -> Vec<OpenAiMessage> {
        let role = match m.role {
            MessageRole::System => "system",
            MessageRole::User => "user",
            MessageRole::Assistant => "assistant",
        };

        match &m.content {
            MessageContent::Text(text) => vec![OpenAiMessage {
                role: role.to_string(),
                content: Some(text.clone()),
                tool_calls: None,
                tool_call_id: None,
            }],

            MessageContent::ToolUse { id, name, input } => vec![OpenAiMessage {
                role: "assistant".to_string(),
                content: None,
                tool_calls: Some(vec![OpenAiToolCall::function(id, name, input)]),
                tool_call_id: None,
            }],

            // Tool results are their own `tool` role messages in OpenAI format.
            MessageContent::ToolResult {
                tool_use_id,
                content,
            } => vec![OpenAiMessage {
                role: "tool".to_string(),
                content: Some(content.clone()),
                tool_calls: None,
                tool_call_id: Some(tool_use_id.clone()),
            }],

            MessageContent::Blocks(blocks) => {
                let mut out = Vec::new();
                let mut text_parts = Vec::new();
                let mut tool_calls = Vec::new();

                for b in blocks {
                    match b {
                        ContentBlock::Text { text } => text_parts.push(text.clone()),
                        ContentBlock::ToolUse { id, name, input } => {
                            tool_calls.push(OpenAiToolCall::function(id, name, input));
                        }
                        ContentBlock::ToolResult {
                            tool_use_id,
                            content,
                        } => out.push(OpenAiMessage {
                            role: "tool".to_string(),
                            content: Some(content.clone()),
                            tool_calls: None,
                            tool_call_id: Some(tool_use_id.clone()),
                        }),
                    }
                }

                if !text_parts.is_empty() || !tool_calls.is_empty() {
                    out.insert(
                        0,
                        OpenAiMessage {
                            role: role.to_string(),
                            content: if text_parts.is_empty() {
                                None
                            } else {
                                Some(text_parts.join("\n"))
                            },
                            tool_calls: if tool_calls.is_empty() {
                                None
                            } else {
                                Some(tool_calls)
                            },
                            tool_call_id: None,
                        },
                    );
                }
                out
            }
        }
    }

    /// Convert an OpenAI response into our `LlmResponse`.
    #[allow(clippy::wrong_self_convention)]
    fn from_api_response(&self, response: OpenAiResponse) -> ReasoningResult<LlmResponse> {
        let choice =
            response.choices.into_iter().next().ok_or_else(|| {
                ReasoningError::ProviderError("no choices in response".to_string())
            })?;

        let finish_reason = match choice.finish_reason.as_deref() {
            Some("stop") => FinishReason::EndTurn,
            Some("length") => FinishReason::MaxTokens,
            Some("tool_calls") => FinishReason::ToolUse,
            Some("content_filter") => FinishReason::ContentFilter,
            _ => FinishReason::EndTurn,
        };

        let content = Self::convert_response_message(&choice.message);

        let usage = response
            .usage
            .map(|u| TokenUsage {
                input_tokens: u.prompt_tokens,
                output_tokens: u.completion_tokens,
            })
            .unwrap_or_default();

        Ok(LlmResponse {
            message: ChatMessage {
                role: MessageRole::Assistant,
                content,
                name: None,
            },
            finish_reason,
            usage,
            model: response.model,
        })
    }

    fn convert_response_message(msg: &OpenAiRespMessage) -> MessageContent {
        let text = msg.content.clone().unwrap_or_default();
        let tool_calls = msg.tool_calls.clone().unwrap_or_default();

        if tool_calls.is_empty() {
            return MessageContent::Text(text);
        }

        // One tool call and no text → a single ToolUse; otherwise mixed Blocks.
        if tool_calls.len() == 1 && text.is_empty() {
            let tc = &tool_calls[0];
            return MessageContent::ToolUse {
                id: tc.id.clone(),
                name: tc.function.name.clone(),
                input: parse_arguments(&tc.function.arguments),
            };
        }

        let mut blocks = Vec::new();
        if !text.is_empty() {
            blocks.push(ContentBlock::Text { text });
        }
        for tc in &tool_calls {
            blocks.push(ContentBlock::ToolUse {
                id: tc.id.clone(),
                name: tc.function.name.clone(),
                input: parse_arguments(&tc.function.arguments),
            });
        }
        MessageContent::Blocks(blocks)
    }

    fn endpoint(&self) -> String {
        format!("{}/v1/chat/completions", self.base_url())
    }
}

#[async_trait]
impl LlmProvider for OllamaProvider {
    fn name(&self) -> &str {
        "ollama"
    }

    fn model(&self) -> &str {
        &self.config.model
    }

    async fn chat(&self, request: LlmRequest) -> ReasoningResult<LlmResponse> {
        let api_request = self.to_api_request(&request);

        debug!(
            model = %api_request.model,
            messages = api_request.messages.len(),
            "Sending request to Ollama"
        );

        // Retry transient failures (429 rate limits, 5xx) with backoff. Ollama
        // Cloud enforces a per-minute budget, so this keeps batch runs robust.
        let mut attempt: u32 = 0;
        loop {
            let mut req = self
                .client
                .post(self.endpoint())
                .header("content-type", "application/json");
            if !self.config.api_key.is_empty() {
                req = req.bearer_auth(&self.config.api_key);
            }

            let response = req.json(&api_request).send().await?;
            let status = response.status();

            if status.is_success() {
                let api_response: OpenAiResponse = response.json().await?;
                return self.from_api_response(api_response);
            }

            let code = status.as_u16();
            let transient = code == 429 || (500..=599).contains(&code);
            if transient && attempt < self.config.max_retries {
                let wait = retry_after_secs(&response).unwrap_or_else(|| backoff_secs(attempt));
                attempt += 1;
                warn!(
                    attempt,
                    wait_secs = wait,
                    http = code,
                    "Ollama transient error; backing off"
                );
                tokio::time::sleep(Duration::from_secs(wait)).await;
                continue;
            }

            let error_body = response.text().await.unwrap_or_default();
            return match code {
                401 | 403 => Err(ReasoningError::AuthenticationFailed(error_body)),
                429 => Err(ReasoningError::RateLimited {
                    retry_after_secs: 60,
                }),
                400 => Err(ReasoningError::InvalidRequest(error_body)),
                _ => Err(ReasoningError::ProviderError(format!(
                    "HTTP {}: {}",
                    status, error_body
                ))),
            };
        }
    }

    async fn chat_stream(
        &self,
        _request: LlmRequest,
    ) -> ReasoningResult<Pin<Box<dyn Stream<Item = ReasoningResult<StreamChunk>> + Send>>> {
        // The benchmark/planning pipeline uses non-streaming `chat`. Streaming
        // SSE parsing can be added later; flag clearly until then.
        let _ = StreamDelta::Empty;
        Err(ReasoningError::Internal(
            "Ollama streaming not yet implemented".to_string(),
        ))
    }

    fn supports_tools(&self) -> bool {
        true
    }

    fn supports_streaming(&self) -> bool {
        false
    }

    fn max_context_length(&self) -> usize {
        // gpt-oss and most Ollama Cloud models expose a 128k context window.
        128_000
    }
}

/// Parse the `Retry-After` header (seconds), capped at 30s.
fn retry_after_secs(response: &reqwest::Response) -> Option<u64> {
    response
        .headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse::<u64>().ok())
        .map(|s| s.min(30))
}

/// Exponential backoff: 3, 6, 12, 24, capped at 30 seconds.
fn backoff_secs(attempt: u32) -> u64 {
    (3u64.saturating_mul(1 << attempt.min(4))).min(30)
}

/// Parse a tool-call `arguments` JSON string into a value (lenient).
fn parse_arguments(raw: &str) -> serde_json::Value {
    if raw.trim().is_empty() {
        return serde_json::json!({});
    }
    serde_json::from_str(raw).unwrap_or_else(|_| serde_json::Value::String(raw.to_string()))
}

// ---------------------------------------------------------------------------
// OpenAI-compatible wire types
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
struct OpenAiRequest {
    model: String,
    messages: Vec<OpenAiMessage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_tokens: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tools: Option<Vec<OpenAiTool>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_choice: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    stop: Option<Vec<String>>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    stream: bool,
}

#[derive(Debug, Serialize)]
struct OpenAiMessage {
    role: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_calls: Option<Vec<OpenAiToolCall>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tool_call_id: Option<String>,
}

impl OpenAiMessage {
    fn system(content: String) -> Self {
        Self {
            role: "system".to_string(),
            content: Some(content),
            tool_calls: None,
            tool_call_id: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct OpenAiToolCall {
    #[serde(default)]
    id: String,
    #[serde(rename = "type", default = "default_function_type")]
    kind: String,
    function: OpenAiFunctionCall,
}

impl OpenAiToolCall {
    fn function(id: &str, name: &str, input: &serde_json::Value) -> Self {
        Self {
            id: id.to_string(),
            kind: "function".to_string(),
            function: OpenAiFunctionCall {
                name: name.to_string(),
                arguments: input.to_string(),
            },
        }
    }
}

fn default_function_type() -> String {
    "function".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct OpenAiFunctionCall {
    name: String,
    /// Arguments are a JSON-encoded string in the OpenAI format.
    #[serde(default)]
    arguments: String,
}

#[derive(Debug, Serialize)]
struct OpenAiTool {
    #[serde(rename = "type")]
    kind: String,
    function: OpenAiFunctionDef,
}

#[derive(Debug, Serialize)]
struct OpenAiFunctionDef {
    name: String,
    description: String,
    parameters: serde_json::Value,
}

#[derive(Debug, Deserialize)]
struct OpenAiResponse {
    #[serde(default)]
    model: String,
    choices: Vec<OpenAiChoice>,
    #[serde(default)]
    usage: Option<OpenAiUsage>,
}

#[derive(Debug, Deserialize)]
struct OpenAiChoice {
    message: OpenAiRespMessage,
    #[serde(default)]
    finish_reason: Option<String>,
}

#[derive(Debug, Deserialize)]
struct OpenAiRespMessage {
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    tool_calls: Option<Vec<OpenAiToolCall>>,
}

#[derive(Debug, Deserialize)]
struct OpenAiUsage {
    #[serde(default)]
    prompt_tokens: usize,
    #[serde(default)]
    completion_tokens: usize,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::ToolDefinition;

    fn provider() -> OllamaProvider {
        OllamaProvider::new(LlmConfig::new("", "gpt-oss:120b")).unwrap()
    }

    #[test]
    fn test_request_conversion_with_system_and_tools() {
        let p = provider();
        let request = LlmRequest {
            messages: vec![ChatMessage::user("Plan a route")],
            tools: Some(vec![ToolDefinition {
                name: "navigate".to_string(),
                description: "go somewhere".to_string(),
                parameters: serde_json::json!({"type": "object"}),
            }]),
            tool_choice: Some(ToolChoice::Auto),
            max_tokens: Some(256),
            temperature: Some(0.2),
            system: Some("You are a planner".to_string()),
            stop_sequences: None,
        };

        let api = p.to_api_request(&request);
        assert_eq!(api.model, "gpt-oss:120b");
        assert_eq!(api.max_tokens, Some(256));
        // system prompt is prepended as a system message
        assert_eq!(api.messages.len(), 2);
        assert_eq!(api.messages[0].role, "system");
        assert_eq!(api.messages[1].role, "user");
        assert!(api.tools.is_some());
        assert_eq!(api.tool_choice, Some(serde_json::json!("auto")));
    }

    #[test]
    fn test_tool_result_becomes_tool_role() {
        let msgs = OllamaProvider::convert_message(&ChatMessage::tool_result("call_1", "ok"));
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0].role, "tool");
        assert_eq!(msgs[0].tool_call_id.as_deref(), Some("call_1"));
    }

    #[test]
    fn test_response_single_tool_call() {
        let msg = OpenAiRespMessage {
            content: None,
            tool_calls: Some(vec![OpenAiToolCall {
                id: "c1".to_string(),
                kind: "function".to_string(),
                function: OpenAiFunctionCall {
                    name: "navigate".to_string(),
                    arguments: r#"{"to":"dock"}"#.to_string(),
                },
            }]),
        };
        match OllamaProvider::convert_response_message(&msg) {
            MessageContent::ToolUse { name, input, .. } => {
                assert_eq!(name, "navigate");
                assert_eq!(input["to"], "dock");
            }
            other => panic!("expected ToolUse, got {:?}", other),
        }
    }

    #[test]
    fn test_response_plain_text() {
        let msg = OpenAiRespMessage {
            content: Some("hello".to_string()),
            tool_calls: None,
        };
        assert_eq!(
            OllamaProvider::convert_response_message(&msg).as_text(),
            Some("hello")
        );
    }

    #[test]
    fn test_parse_arguments_lenient() {
        assert_eq!(parse_arguments("{}"), serde_json::json!({}));
        assert_eq!(parse_arguments(""), serde_json::json!({}));
        assert_eq!(parse_arguments("not json"), serde_json::json!("not json"));
    }
}
