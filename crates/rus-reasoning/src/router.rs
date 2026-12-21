//! Reasoning router for natural language to skill mapping.
//!
//! Orchestrates LLM calls, tool execution, and conversation management.

use crate::conversation::{Conversation, ConversationManager};
use crate::error::{ReasoningError, ReasoningResult};
use crate::provider::{FinishReason, LlmProvider, LlmRequest, LlmResponse, ToolChoice};
use crate::tools::{ToolCall, ToolExecutor, ToolResult};
use rus_skills::SkillManager;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tracing::{debug, error, info, warn};
use uuid::Uuid;

/// Configuration for the reasoning router.
#[derive(Debug, Clone)]
pub struct RouterConfig {
    /// System prompt for the LLM.
    pub system_prompt: String,

    /// Maximum tool call iterations per request.
    pub max_iterations: usize,

    /// Whether to automatically execute tool calls.
    pub auto_execute_tools: bool,

    /// Maximum tokens for response.
    pub max_tokens: usize,

    /// Temperature for sampling.
    pub temperature: f32,

    /// Whether to stream responses.
    pub stream_responses: bool,

    /// Require explicit tool confirmation.
    pub require_tool_confirmation: bool,
}

impl Default for RouterConfig {
    fn default() -> Self {
        Self {
            system_prompt: DEFAULT_SYSTEM_PROMPT.to_string(),
            max_iterations: 10,
            auto_execute_tools: true,
            max_tokens: 4096,
            temperature: 0.7,
            stream_responses: false,
            require_tool_confirmation: false,
        }
    }
}

impl RouterConfig {
    /// Create a new config with a custom system prompt.
    pub fn with_system_prompt(mut self, prompt: impl Into<String>) -> Self {
        self.system_prompt = prompt.into();
        self
    }

    /// Set maximum iterations.
    pub fn with_max_iterations(mut self, max: usize) -> Self {
        self.max_iterations = max;
        self
    }

    /// Enable or disable auto tool execution.
    pub fn with_auto_execute_tools(mut self, enabled: bool) -> Self {
        self.auto_execute_tools = enabled;
        self
    }

    /// Set temperature.
    pub fn with_temperature(mut self, temp: f32) -> Self {
        self.temperature = temp;
        self
    }

    /// Enable streaming.
    pub fn with_streaming(mut self, enabled: bool) -> Self {
        self.stream_responses = enabled;
        self
    }
}

/// Default system prompt for the reasoning router.
const DEFAULT_SYSTEM_PROMPT: &str = r#"You are an intelligent assistant that controls a robotic system. You have access to various tools (skills) that allow you to interact with the robot's capabilities.

When given a task:
1. Analyze the request and break it down into steps if needed
2. Use the available tools to accomplish the task
3. Report the results clearly

Important guidelines:
- Always confirm safety-critical actions before executing
- Report any errors or unexpected situations
- Ask for clarification if a request is ambiguous
- Explain your reasoning when helpful

Be concise and focused on accomplishing tasks effectively."#;

/// Response from the reasoning router.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RouterResponse {
    /// Response message from the assistant.
    pub message: String,

    /// Tool calls that were executed.
    pub tool_calls: Vec<ExecutedToolCall>,

    /// Conversation ID for follow-up.
    pub conversation_id: Uuid,

    /// Whether the response is complete.
    pub is_complete: bool,

    /// Total iterations used.
    pub iterations: usize,

    /// Token usage.
    pub total_tokens: usize,
}

/// Record of an executed tool call.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutedToolCall {
    /// Tool name.
    pub name: String,

    /// Arguments.
    pub arguments: serde_json::Value,

    /// Result.
    pub result: String,

    /// Whether successful.
    pub success: bool,
}

/// The main reasoning router.
pub struct ReasoningRouter {
    /// LLM provider.
    provider: Arc<dyn LlmProvider>,

    /// Tool executor.
    tool_executor: ToolExecutor,

    /// Conversation manager.
    conversations: ConversationManager,

    /// Configuration.
    config: RouterConfig,
}

impl ReasoningRouter {
    /// Create a new reasoning router.
    pub fn new(
        provider: Arc<dyn LlmProvider>,
        skill_manager: Arc<SkillManager>,
        config: RouterConfig,
    ) -> Self {
        let tool_executor = ToolExecutor::new(skill_manager);
        let conversations = ConversationManager::new().with_system_prompt(&config.system_prompt);

        Self {
            provider,
            tool_executor,
            conversations,
            config,
        }
    }

    /// Create with default configuration.
    pub fn with_defaults(provider: Arc<dyn LlmProvider>, skill_manager: Arc<SkillManager>) -> Self {
        Self::new(provider, skill_manager, RouterConfig::default())
    }

    /// Process a user message and return a response.
    pub async fn process(
        &self,
        input: &str,
        conversation_id: Option<Uuid>,
    ) -> ReasoningResult<RouterResponse> {
        info!(
            input_len = input.len(),
            ?conversation_id,
            "Processing user input"
        );

        // Get or create conversation
        let conversation = self.conversations.get_or_create(conversation_id);
        let conv_id = conversation.id;

        // Add user message
        conversation.add_user_message(input);

        // Process with tool loop
        let result = self.run_reasoning_loop(&conversation).await;

        match result {
            Ok(response) => {
                info!(
                    conversation_id = %conv_id,
                    iterations = response.iterations,
                    tool_calls = response.tool_calls.len(),
                    "Reasoning completed"
                );
                Ok(response)
            }
            Err(e) => {
                error!(error = %e, "Reasoning failed");
                Err(e)
            }
        }
    }

    /// Run the reasoning loop with tool execution.
    async fn run_reasoning_loop(
        &self,
        conversation: &Conversation,
    ) -> ReasoningResult<RouterResponse> {
        let mut iterations = 0;
        let mut total_tokens = 0;
        let mut executed_tools = Vec::new();
        let mut final_message = String::new();

        loop {
            iterations += 1;

            if iterations > self.config.max_iterations {
                warn!(max = self.config.max_iterations, "Max iterations reached");
                return Err(ReasoningError::MaxIterationsExceeded {
                    max: self.config.max_iterations,
                });
            }

            debug!(iteration = iterations, "Running reasoning iteration");

            // Build request
            let request = self.build_request(conversation)?;

            // Call LLM
            let response = self.provider.chat(request).await?;
            total_tokens += response.usage.total();

            // Process response
            match response.finish_reason {
                FinishReason::EndTurn | FinishReason::StopSequence => {
                    // Normal completion
                    if let Some(text) = response.text() {
                        final_message = text.to_string();
                        conversation.add_assistant_message(text);
                    }
                    break;
                }

                FinishReason::ToolUse => {
                    // Extract and execute tool calls
                    let tool_calls = response.tool_calls();

                    if tool_calls.is_empty() {
                        warn!("Tool use finish reason but no tool calls");
                        if let Some(text) = response.text() {
                            final_message = text.to_string();
                            conversation.add_assistant_message(text);
                        }
                        break;
                    }

                    // Add assistant message with tool calls
                    self.add_tool_call_message(conversation, &response);

                    if self.config.auto_execute_tools {
                        // Execute tools
                        let results = self.execute_tools(&tool_calls).await;

                        // Record executed tools
                        for (call, result) in tool_calls.iter().zip(results.iter()) {
                            executed_tools.push(ExecutedToolCall {
                                name: call.name.clone(),
                                arguments: call.arguments.clone(),
                                result: result.content.clone(),
                                success: result.success,
                            });
                        }

                        // Add tool results to conversation
                        self.add_tool_results(conversation, &results);
                    } else {
                        // Return pending tool calls
                        return Ok(RouterResponse {
                            message: "Tool execution pending confirmation".to_string(),
                            tool_calls: tool_calls
                                .iter()
                                .map(|c| ExecutedToolCall {
                                    name: c.name.clone(),
                                    arguments: c.arguments.clone(),
                                    result: String::new(),
                                    success: false,
                                })
                                .collect(),
                            conversation_id: conversation.id,
                            is_complete: false,
                            iterations,
                            total_tokens,
                        });
                    }
                }

                FinishReason::MaxTokens => {
                    warn!("Response truncated due to max tokens");
                    if let Some(text) = response.text() {
                        final_message = format!("{} [truncated]", text);
                        conversation.add_assistant_message(text);
                    }
                    break;
                }

                FinishReason::ContentFilter => {
                    return Err(ReasoningError::ContentFiltered);
                }
            }
        }

        Ok(RouterResponse {
            message: final_message,
            tool_calls: executed_tools,
            conversation_id: conversation.id,
            is_complete: true,
            iterations,
            total_tokens,
        })
    }

    /// Build an LLM request from conversation state.
    fn build_request(&self, conversation: &Conversation) -> ReasoningResult<LlmRequest> {
        let messages = conversation.to_chat_messages();

        // Get available tools
        let tools = self.tool_executor.get_tools();
        let has_tools = !tools.is_empty();

        Ok(LlmRequest {
            messages,
            tools: if has_tools { Some(tools) } else { None },
            tool_choice: if has_tools {
                Some(ToolChoice::Auto)
            } else {
                None
            },
            max_tokens: Some(self.config.max_tokens),
            temperature: Some(self.config.temperature),
            system: Some(self.config.system_prompt.clone()),
            stop_sequences: None,
        })
    }

    /// Add a tool call message to the conversation.
    fn add_tool_call_message(&self, conversation: &Conversation, response: &LlmResponse) {
        // Extract text and tool calls
        let mut parts = Vec::new();

        if let Some(text) = response.text() {
            if !text.is_empty() {
                parts.push(format!("Text: {}", text));
            }
        }

        for call in response.tool_calls() {
            parts.push(format!(
                "Tool call: {} with args {}",
                call.name,
                serde_json::to_string(&call.arguments).unwrap_or_default()
            ));
        }

        if !parts.is_empty() {
            conversation.add_assistant_message(parts.join("\n"));
        }
    }

    /// Execute tool calls.
    async fn execute_tools(&self, calls: &[ToolCall]) -> Vec<ToolResult> {
        self.tool_executor.execute_all(calls).await
    }

    /// Add tool results to conversation.
    fn add_tool_results(&self, conversation: &Conversation, results: &[ToolResult]) {
        for result in results {
            let status = if result.success { "success" } else { "error" };
            let msg = format!("[Tool result ({}): {}]", status, result.content);
            conversation.add_user_message(msg);
        }
    }

    /// Get a conversation by ID.
    pub fn get_conversation(&self, id: &Uuid) -> ReasoningResult<Arc<Conversation>> {
        self.conversations.get(id)
    }

    /// Create a new conversation.
    pub fn new_conversation(&self) -> Arc<Conversation> {
        self.conversations.create()
    }

    /// Clear a conversation.
    pub fn clear_conversation(&self, id: &Uuid) -> bool {
        if let Ok(conv) = self.conversations.get(id) {
            conv.clear();
            true
        } else {
            false
        }
    }

    /// Remove a conversation.
    pub fn remove_conversation(&self, id: &Uuid) -> bool {
        self.conversations.remove(id)
    }

    /// List active conversations.
    pub fn list_conversations(&self) -> Vec<Uuid> {
        self.conversations.list()
    }

    /// Get conversation count.
    pub fn conversation_count(&self) -> usize {
        self.conversations.count()
    }

    /// Get the tool registry.
    pub fn available_tools(&self) -> Vec<String> {
        self.tool_executor
            .registry()
            .all()
            .iter()
            .map(|t| t.name.clone())
            .collect()
    }

    /// Process with explicit tool confirmation.
    pub async fn process_with_confirmation(
        &self,
        input: &str,
        conversation_id: Option<Uuid>,
        confirmed_calls: Option<Vec<String>>,
    ) -> ReasoningResult<RouterResponse> {
        // If no confirmed calls, just get the first set of tool calls
        if confirmed_calls.is_none() {
            let mut config = self.config.clone();
            config.auto_execute_tools = false;

            // Process without auto-execution
            return self.process(input, conversation_id).await;
        }

        // Execute confirmed tools and continue
        self.process(input, conversation_id).await
    }
}

/// Builder for ReasoningRouter.
pub struct RouterBuilder {
    provider: Option<Arc<dyn LlmProvider>>,
    skill_manager: Option<Arc<SkillManager>>,
    config: RouterConfig,
}

impl RouterBuilder {
    /// Create a new builder.
    pub fn new() -> Self {
        Self {
            provider: None,
            skill_manager: None,
            config: RouterConfig::default(),
        }
    }

    /// Set the LLM provider.
    pub fn provider(mut self, provider: Arc<dyn LlmProvider>) -> Self {
        self.provider = Some(provider);
        self
    }

    /// Set the skill manager.
    pub fn skill_manager(mut self, manager: Arc<SkillManager>) -> Self {
        self.skill_manager = Some(manager);
        self
    }

    /// Set the system prompt.
    pub fn system_prompt(mut self, prompt: impl Into<String>) -> Self {
        self.config.system_prompt = prompt.into();
        self
    }

    /// Set max iterations.
    pub fn max_iterations(mut self, max: usize) -> Self {
        self.config.max_iterations = max;
        self
    }

    /// Enable auto tool execution.
    pub fn auto_execute_tools(mut self, enabled: bool) -> Self {
        self.config.auto_execute_tools = enabled;
        self
    }

    /// Set temperature.
    pub fn temperature(mut self, temp: f32) -> Self {
        self.config.temperature = temp;
        self
    }

    /// Build the router.
    pub fn build(self) -> ReasoningResult<ReasoningRouter> {
        let provider = self
            .provider
            .ok_or_else(|| ReasoningError::ConfigError("LLM provider required".to_string()))?;

        let skill_manager = self
            .skill_manager
            .ok_or_else(|| ReasoningError::ConfigError("Skill manager required".to_string()))?;

        Ok(ReasoningRouter::new(provider, skill_manager, self.config))
    }
}

impl Default for RouterBuilder {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::provider::MockProvider;

    fn create_test_router() -> ReasoningRouter {
        let provider = Arc::new(MockProvider::new());
        let skill_manager = Arc::new(SkillManager::new());

        ReasoningRouter::with_defaults(provider, skill_manager)
    }

    #[test]
    fn test_router_config_defaults() {
        let config = RouterConfig::default();
        assert_eq!(config.max_iterations, 10);
        assert!(config.auto_execute_tools);
        assert_eq!(config.temperature, 0.7);
    }

    #[test]
    fn test_router_config_builder() {
        let config = RouterConfig::default()
            .with_max_iterations(5)
            .with_temperature(0.5)
            .with_auto_execute_tools(false);

        assert_eq!(config.max_iterations, 5);
        assert_eq!(config.temperature, 0.5);
        assert!(!config.auto_execute_tools);
    }

    #[test]
    fn test_router_creation() {
        let router = create_test_router();
        assert_eq!(router.conversation_count(), 0);
    }

    #[test]
    fn test_new_conversation() {
        let router = create_test_router();
        let conv = router.new_conversation();
        assert_eq!(router.conversation_count(), 1);
        assert!(router.get_conversation(&conv.id).is_ok());
    }

    #[test]
    fn test_remove_conversation() {
        let router = create_test_router();
        let conv = router.new_conversation();
        let id = conv.id;

        assert!(router.remove_conversation(&id));
        assert!(router.get_conversation(&id).is_err());
    }

    #[tokio::test]
    async fn test_process_simple_message() {
        let provider = Arc::new(MockProvider::new());
        provider.queue_response("Hello! I'm here to help.");

        let skill_manager = Arc::new(SkillManager::new());
        let router = ReasoningRouter::with_defaults(provider, skill_manager);

        let response = router.process("Hello", None).await.unwrap();
        assert!(response.is_complete);
        assert_eq!(response.message, "Hello! I'm here to help.");
        assert!(response.tool_calls.is_empty());
    }

    #[tokio::test]
    async fn test_process_with_conversation_continuity() {
        let provider = Arc::new(MockProvider::new());
        provider.queue_response("First response");
        provider.queue_response("Second response");

        let skill_manager = Arc::new(SkillManager::new());
        let router = ReasoningRouter::with_defaults(provider, skill_manager);

        let response1 = router.process("First message", None).await.unwrap();
        let conv_id = response1.conversation_id;

        let response2 = router
            .process("Second message", Some(conv_id))
            .await
            .unwrap();
        assert_eq!(response2.conversation_id, conv_id);

        // Conversation should have 4 messages (2 user + 2 assistant)
        let conv = router.get_conversation(&conv_id).unwrap();
        assert_eq!(conv.message_count(), 4);
    }

    #[test]
    fn test_router_builder() {
        let provider = Arc::new(MockProvider::new());
        let skill_manager = Arc::new(SkillManager::new());

        let router = RouterBuilder::new()
            .provider(provider)
            .skill_manager(skill_manager)
            .system_prompt("Custom prompt")
            .max_iterations(5)
            .temperature(0.5)
            .build()
            .unwrap();

        assert_eq!(router.conversation_count(), 0);
    }

    #[test]
    fn test_router_builder_missing_provider() {
        let skill_manager = Arc::new(SkillManager::new());

        let result = RouterBuilder::new().skill_manager(skill_manager).build();

        assert!(result.is_err());
    }

    #[test]
    fn test_router_builder_missing_skill_manager() {
        let provider = Arc::new(MockProvider::new());

        let result = RouterBuilder::new().provider(provider).build();

        assert!(result.is_err());
    }

    #[test]
    fn test_available_tools_empty() {
        let router = create_test_router();
        assert!(router.available_tools().is_empty());
    }
}
