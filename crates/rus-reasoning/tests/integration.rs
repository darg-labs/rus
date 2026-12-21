//! Integration tests for the reasoning module.

use rus_reasoning::{
    Conversation, ConversationManager, Message, MockProvider, ReasoningRouter,
    ReasoningSecurityGuard, RouterConfig, SecurityConfig, ToolCall, ToolCallDecision,
    ToolDefinition, ToolRegistry,
};
use rus_security::context::{Identity, SecurityContext};
use rus_skills::SkillManager;
use std::sync::Arc;

/// Test basic router creation and processing.
#[tokio::test]
async fn test_router_basic_processing() {
    let provider = Arc::new(MockProvider::new());
    provider.queue_response("I'll help you navigate to the kitchen.");

    let skill_manager = Arc::new(SkillManager::new());
    let router = ReasoningRouter::with_defaults(provider, skill_manager);

    let response = router.process("Go to the kitchen", None).await.unwrap();

    assert!(response.is_complete);
    assert_eq!(response.iterations, 1);
    assert!(response.message.contains("kitchen"));
}

/// Test conversation continuity.
#[tokio::test]
async fn test_conversation_continuity() {
    let provider = Arc::new(MockProvider::new());
    provider.queue_response("Hello! How can I help?");
    provider.queue_response("Sure, I'll navigate to the kitchen.");
    provider.queue_response("I've arrived at the kitchen.");

    let skill_manager = Arc::new(SkillManager::new());
    let router = ReasoningRouter::with_defaults(provider, skill_manager);

    // First message
    let response1 = router.process("Hello", None).await.unwrap();
    let conv_id = response1.conversation_id;

    // Second message in same conversation
    let response2 = router
        .process("Take me to the kitchen", Some(conv_id))
        .await
        .unwrap();
    assert_eq!(response2.conversation_id, conv_id);

    // Third message in same conversation
    let response3 = router
        .process("What's your status?", Some(conv_id))
        .await
        .unwrap();
    assert_eq!(response3.conversation_id, conv_id);

    // Verify conversation has all messages
    let conv = router.get_conversation(&conv_id).unwrap();
    assert_eq!(conv.message_count(), 6); // 3 user + 3 assistant
}

/// Test conversation management.
#[tokio::test]
async fn test_conversation_management() {
    let provider = Arc::new(MockProvider::new());
    let skill_manager = Arc::new(SkillManager::new());
    let router = ReasoningRouter::with_defaults(provider, skill_manager);

    // Create multiple conversations
    let conv1 = router.new_conversation();
    let conv2 = router.new_conversation();
    let conv3 = router.new_conversation();

    assert_eq!(router.conversation_count(), 3);

    // List conversations
    let ids = router.list_conversations();
    assert_eq!(ids.len(), 3);
    assert!(ids.contains(&conv1.id));
    assert!(ids.contains(&conv2.id));
    assert!(ids.contains(&conv3.id));

    // Remove a conversation
    assert!(router.remove_conversation(&conv2.id));
    assert_eq!(router.conversation_count(), 2);
    assert!(router.get_conversation(&conv2.id).is_err());
}

/// Test Conversation struct directly.
#[test]
fn test_conversation_message_handling() {
    let conv = Conversation::new()
        .with_system_prompt("You are a helpful robot assistant.")
        .with_max_messages(5);

    // Add messages
    conv.add_user_message("Hello");
    conv.add_assistant_message("Hi there!");
    conv.add_user_message("Navigate to kitchen");
    conv.add_assistant_message("Navigating...");

    assert_eq!(conv.message_count(), 4);
    assert!(conv.system_prompt.is_some());

    // Test trimming
    conv.add_user_message("Message 5");
    conv.add_assistant_message("Message 6");

    assert_eq!(conv.message_count(), 5); // Trimmed to max

    // Clear conversation
    conv.clear();
    assert_eq!(conv.message_count(), 0);
}

/// Test tool registry.
#[test]
fn test_tool_registry() {
    let mut registry = ToolRegistry::new();

    registry.register(ToolDefinition::new(
        "navigate_to",
        "Navigate the robot to a specific location",
        serde_json::json!({
            "type": "object",
            "properties": {
                "location": {"type": "string", "description": "Target location"}
            },
            "required": ["location"]
        }),
    ));

    registry.register(ToolDefinition::new(
        "speak",
        "Make the robot speak a message",
        serde_json::json!({
            "type": "object",
            "properties": {
                "message": {"type": "string", "description": "Message to speak"}
            },
            "required": ["message"]
        }),
    ));

    assert_eq!(registry.len(), 2);
    assert!(registry.contains("navigate_to"));
    assert!(registry.contains("speak"));
    assert!(!registry.contains("unknown"));

    let tool = registry.get("navigate_to").unwrap();
    assert_eq!(tool.name, "navigate_to");

    // Filter by names
    let filtered = registry.by_names(&["speak"]);
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].name, "speak");
}

/// Test security guard blocking tools.
#[tokio::test]
async fn test_security_guard_blocked_tools() {
    let config = SecurityConfig::default()
        .without_authorization()
        .with_blocked_tool("dangerous_tool");

    let guard = ReasoningSecurityGuard::new(config);
    let context = SecurityContext::new(Identity::new("test_user"));

    // Blocked tool
    let call = ToolCall::new("call_1", "dangerous_tool", serde_json::json!({}));
    let decision = guard.check_tool_call(&call, &context).await.unwrap();
    assert!(matches!(decision, ToolCallDecision::Blocked { .. }));

    // Allowed tool
    let call = ToolCall::new("call_2", "safe_tool", serde_json::json!({}));
    let decision = guard.check_tool_call(&call, &context).await.unwrap();
    assert!(matches!(decision, ToolCallDecision::Allowed));
}

/// Test security guard confirmation required.
#[tokio::test]
async fn test_security_guard_confirmation_required() {
    let config = SecurityConfig::default().without_authorization();
    let guard = ReasoningSecurityGuard::new(config);
    let context = SecurityContext::new(Identity::new("operator"));

    // Default confirmation-required tools
    let call = ToolCall::new("call_1", "emergency_stop", serde_json::json!({}));
    let decision = guard.check_tool_call(&call, &context).await.unwrap();
    assert!(decision.requires_confirmation());

    let call = ToolCall::new("call_2", "shutdown", serde_json::json!({}));
    let decision = guard.check_tool_call(&call, &context).await.unwrap();
    assert!(decision.requires_confirmation());

    // Non-confirmation tool
    let call = ToolCall::new("call_3", "navigate", serde_json::json!({}));
    let decision = guard.check_tool_call(&call, &context).await.unwrap();
    assert!(decision.is_allowed());
}

/// Test router configuration.
#[test]
fn test_router_config() {
    let config = RouterConfig::default()
        .with_max_iterations(5)
        .with_temperature(0.5)
        .with_auto_execute_tools(false);

    assert_eq!(config.max_iterations, 5);
    assert_eq!(config.temperature, 0.5);
    assert!(!config.auto_execute_tools);
}

/// Test Message creation.
#[test]
fn test_message_creation() {
    let user_msg = Message::user("Hello robot");
    assert_eq!(user_msg.content, "Hello robot");

    let assistant_msg = Message::assistant("Hello! How can I help?");
    assert_eq!(assistant_msg.content, "Hello! How can I help?");

    let system_msg = Message::system("You are a helpful assistant");
    assert_eq!(system_msg.content, "You are a helpful assistant");

    // With metadata
    let msg = Message::user("test").with_metadata(serde_json::json!({"priority": "high"}));
    assert!(msg.metadata.is_object());
}

/// Test conversation manager with system prompt.
#[test]
fn test_conversation_manager() {
    let manager = ConversationManager::new().with_system_prompt("You are a robot assistant.");

    let conv = manager.create();
    assert!(conv.system_prompt.is_some());
    assert!(conv.system_prompt.as_ref().unwrap().contains("robot"));

    // Get conversation
    let retrieved = manager.get(&conv.id).unwrap();
    assert_eq!(retrieved.id, conv.id);

    // Get or create
    let existing = manager.get_or_create(Some(conv.id));
    assert_eq!(existing.id, conv.id);

    let new_conv = manager.get_or_create(None);
    assert_ne!(new_conv.id, conv.id);

    assert_eq!(manager.count(), 2);
}

/// Test tool call validation.
#[test]
fn test_tool_call_validation() {
    let tool = ToolDefinition::new(
        "test_tool",
        "A test tool",
        serde_json::json!({
            "type": "object",
            "properties": {
                "required_field": {"type": "string"},
                "optional_field": {"type": "number"}
            },
            "required": ["required_field"]
        }),
    );

    // Valid call
    let valid_call = ToolCall::new(
        "call_1",
        "test_tool",
        serde_json::json!({"required_field": "value"}),
    );
    assert!(valid_call.validate(&tool).is_ok());

    // Invalid call - missing required field
    let invalid_call = ToolCall::new("call_2", "test_tool", serde_json::json!({}));
    assert!(invalid_call.validate(&tool).is_err());
}

/// Test tool call decision methods.
#[test]
fn test_tool_call_decision() {
    // Allowed
    let allowed = ToolCallDecision::Allowed;
    assert!(allowed.is_allowed());
    assert!(!allowed.requires_confirmation());
    assert!(!allowed.is_blocked());

    // Requires confirmation
    let confirmation = ToolCallDecision::RequiresConfirmation {
        reason: "Critical operation".to_string(),
    };
    assert!(!confirmation.is_allowed());
    assert!(confirmation.requires_confirmation());
    assert!(!confirmation.is_blocked());

    // Denied
    let denied = ToolCallDecision::Denied {
        reason: "Not authorized".to_string(),
    };
    assert!(!denied.is_allowed());
    assert!(!denied.requires_confirmation());
    assert!(denied.is_blocked());

    // Blocked
    let blocked = ToolCallDecision::Blocked {
        reason: "Tool blocked".to_string(),
    };
    assert!(!blocked.is_allowed());
    assert!(blocked.is_blocked());
}

/// Test security config builder pattern.
#[test]
fn test_security_config_builder() {
    let config = SecurityConfig::default()
        .without_authorization()
        .without_auditing()
        .with_blocked_tool("tool1")
        .with_blocked_tool("tool2")
        .with_confirmation_required("sensitive_op");

    assert!(!config.require_authorization);
    assert!(!config.audit_all_operations);
    assert_eq!(config.blocked_tools.len(), 2);
    assert!(config
        .confirmation_required_tools
        .contains(&"sensitive_op".to_string()));
}

/// Test conversation summary.
#[test]
fn test_conversation_summary() {
    let conv = Conversation::new().with_system_prompt("System prompt");

    conv.add_user_message("Hello");
    conv.add_assistant_message("Hi!");
    conv.add_user_message("How are you?");

    let summary = conv.summary();
    assert_eq!(summary.message_count, 3);
    assert!(summary.has_system_prompt);
    assert!(summary.estimated_tokens > 0);
}
