//! Conversation and context management.
//!
//! Manages multi-turn dialogs and conversation state.

use crate::error::{ReasoningError, ReasoningResult};
use crate::provider::{ChatMessage, MessageContent, MessageRole};
use chrono::{DateTime, Utc};
use dashmap::DashMap;
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;
use tracing::{debug, info, warn};
use uuid::Uuid;

/// Re-export MessageRole for convenience.
pub use crate::provider::MessageRole as ConversationRole;

/// A message in a conversation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    /// Unique message ID.
    pub id: Uuid,

    /// Message role.
    pub role: MessageRole,

    /// Message content.
    pub content: String,

    /// Timestamp.
    pub timestamp: DateTime<Utc>,

    /// Optional metadata.
    #[serde(default)]
    pub metadata: serde_json::Value,

    /// Tool calls in this message (if any).
    #[serde(default)]
    pub tool_calls: Vec<String>,

    /// Tool results in this message (if any).
    #[serde(default)]
    pub tool_results: Vec<String>,
}

impl Message {
    /// Create a new message.
    pub fn new(role: MessageRole, content: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4(),
            role,
            content: content.into(),
            timestamp: Utc::now(),
            metadata: serde_json::Value::Null,
            tool_calls: Vec::new(),
            tool_results: Vec::new(),
        }
    }

    /// Create a user message.
    pub fn user(content: impl Into<String>) -> Self {
        Self::new(MessageRole::User, content)
    }

    /// Create an assistant message.
    pub fn assistant(content: impl Into<String>) -> Self {
        Self::new(MessageRole::Assistant, content)
    }

    /// Create a system message.
    pub fn system(content: impl Into<String>) -> Self {
        Self::new(MessageRole::System, content)
    }

    /// Set metadata.
    pub fn with_metadata(mut self, metadata: serde_json::Value) -> Self {
        self.metadata = metadata;
        self
    }

    /// Convert to ChatMessage.
    pub fn to_chat_message(&self) -> ChatMessage {
        ChatMessage {
            role: self.role,
            content: MessageContent::Text(self.content.clone()),
            name: None,
        }
    }

    /// Estimate token count.
    pub fn estimate_tokens(&self) -> usize {
        self.content.len() / 4
    }
}

impl From<ChatMessage> for Message {
    fn from(msg: ChatMessage) -> Self {
        let content = match msg.content {
            MessageContent::Text(s) => s,
            MessageContent::ToolUse { name, input, .. } => {
                format!("[Tool call: {} with {:?}]", name, input)
            }
            MessageContent::ToolResult { content, .. } => {
                format!("[Tool result: {}]", content)
            }
            MessageContent::Blocks(blocks) => {
                blocks
                    .iter()
                    .filter_map(|b| match b {
                        crate::provider::ContentBlock::Text { text } => Some(text.clone()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            }
        };

        Self::new(msg.role, content)
    }
}

/// A conversation session.
#[derive(Debug)]
pub struct Conversation {
    /// Conversation ID.
    pub id: Uuid,

    /// System prompt.
    pub system_prompt: Option<String>,

    /// Messages in the conversation.
    messages: RwLock<VecDeque<Message>>,

    /// Maximum messages to keep.
    max_messages: usize,

    /// Maximum tokens to keep.
    max_tokens: usize,

    /// Created timestamp.
    pub created_at: DateTime<Utc>,

    /// Last activity timestamp.
    pub last_activity: RwLock<DateTime<Utc>>,

    /// Custom metadata.
    pub metadata: RwLock<serde_json::Value>,
}

impl Conversation {
    /// Create a new conversation.
    pub fn new() -> Self {
        let now = Utc::now();
        Self {
            id: Uuid::new_v4(),
            system_prompt: None,
            messages: RwLock::new(VecDeque::new()),
            max_messages: 100,
            max_tokens: 100000,
            created_at: now,
            last_activity: RwLock::new(now),
            metadata: RwLock::new(serde_json::Value::Null),
        }
    }

    /// Create with a system prompt.
    pub fn with_system_prompt(mut self, prompt: impl Into<String>) -> Self {
        self.system_prompt = Some(prompt.into());
        self
    }

    /// Set maximum messages.
    pub fn with_max_messages(mut self, max: usize) -> Self {
        self.max_messages = max;
        self
    }

    /// Set maximum tokens.
    pub fn with_max_tokens(mut self, max: usize) -> Self {
        self.max_tokens = max;
        self
    }

    /// Add a message to the conversation.
    pub fn add_message(&self, message: Message) {
        let mut messages = self.messages.write();
        messages.push_back(message);
        *self.last_activity.write() = Utc::now();

        // Trim if needed
        self.trim_messages(&mut messages);
    }

    /// Add a user message.
    pub fn add_user_message(&self, content: impl Into<String>) {
        self.add_message(Message::user(content));
    }

    /// Add an assistant message.
    pub fn add_assistant_message(&self, content: impl Into<String>) {
        self.add_message(Message::assistant(content));
    }

    /// Get all messages.
    pub fn messages(&self) -> Vec<Message> {
        self.messages.read().iter().cloned().collect()
    }

    /// Get messages as ChatMessage for LLM.
    pub fn to_chat_messages(&self) -> Vec<ChatMessage> {
        self.messages
            .read()
            .iter()
            .map(|m| m.to_chat_message())
            .collect()
    }

    /// Get the last N messages.
    pub fn last_messages(&self, n: usize) -> Vec<Message> {
        let messages = self.messages.read();
        messages.iter().rev().take(n).cloned().collect()
    }

    /// Get message count.
    pub fn message_count(&self) -> usize {
        self.messages.read().len()
    }

    /// Estimate total tokens.
    pub fn estimate_tokens(&self) -> usize {
        let messages = self.messages.read();
        let msg_tokens: usize = messages.iter().map(|m| m.estimate_tokens()).sum();
        let system_tokens = self
            .system_prompt
            .as_ref()
            .map(|s| s.len() / 4)
            .unwrap_or(0);
        msg_tokens + system_tokens
    }

    /// Check if conversation is too long.
    pub fn is_over_limit(&self) -> bool {
        self.estimate_tokens() > self.max_tokens
    }

    /// Trim old messages to stay within limits.
    fn trim_messages(&self, messages: &mut VecDeque<Message>) {
        // Trim by count
        while messages.len() > self.max_messages {
            messages.pop_front();
        }

        // Trim by tokens
        let mut total_tokens: usize = messages.iter().map(|m| m.estimate_tokens()).sum();
        while total_tokens > self.max_tokens && messages.len() > 1 {
            if let Some(removed) = messages.pop_front() {
                total_tokens -= removed.estimate_tokens();
            }
        }
    }

    /// Clear the conversation.
    pub fn clear(&self) {
        self.messages.write().clear();
        *self.last_activity.write() = Utc::now();
    }

    /// Get conversation age.
    pub fn age(&self) -> Duration {
        let now = Utc::now();
        (now - self.created_at).to_std().unwrap_or_default()
    }

    /// Get time since last activity.
    pub fn idle_time(&self) -> Duration {
        let now = Utc::now();
        let last = *self.last_activity.read();
        (now - last).to_std().unwrap_or_default()
    }

    /// Set metadata.
    pub fn set_metadata(&self, metadata: serde_json::Value) {
        *self.metadata.write() = metadata;
    }

    /// Get metadata.
    pub fn get_metadata(&self) -> serde_json::Value {
        self.metadata.read().clone()
    }

    /// Create a summary of the conversation.
    pub fn summary(&self) -> ConversationSummary {
        let messages = self.messages.read();
        ConversationSummary {
            id: self.id,
            message_count: messages.len(),
            estimated_tokens: self.estimate_tokens(),
            created_at: self.created_at,
            last_activity: *self.last_activity.read(),
            has_system_prompt: self.system_prompt.is_some(),
        }
    }
}

impl Default for Conversation {
    fn default() -> Self {
        Self::new()
    }
}

impl Clone for Conversation {
    fn clone(&self) -> Self {
        Self {
            id: self.id,
            system_prompt: self.system_prompt.clone(),
            messages: RwLock::new(self.messages.read().clone()),
            max_messages: self.max_messages,
            max_tokens: self.max_tokens,
            created_at: self.created_at,
            last_activity: RwLock::new(*self.last_activity.read()),
            metadata: RwLock::new(self.metadata.read().clone()),
        }
    }
}

/// Summary of a conversation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversationSummary {
    /// Conversation ID.
    pub id: Uuid,

    /// Number of messages.
    pub message_count: usize,

    /// Estimated token count.
    pub estimated_tokens: usize,

    /// Created timestamp.
    pub created_at: DateTime<Utc>,

    /// Last activity timestamp.
    pub last_activity: DateTime<Utc>,

    /// Whether there's a system prompt.
    pub has_system_prompt: bool,
}

/// Manager for multiple conversations.
pub struct ConversationManager {
    /// Active conversations.
    conversations: DashMap<Uuid, Arc<Conversation>>,

    /// Default system prompt.
    default_system_prompt: Option<String>,

    /// Maximum idle time before expiration.
    max_idle_time: Duration,

    /// Maximum conversations.
    max_conversations: usize,
}

impl ConversationManager {
    /// Create a new conversation manager.
    pub fn new() -> Self {
        Self {
            conversations: DashMap::new(),
            default_system_prompt: None,
            max_idle_time: Duration::from_secs(3600), // 1 hour
            max_conversations: 1000,
        }
    }

    /// Set the default system prompt.
    pub fn with_system_prompt(mut self, prompt: impl Into<String>) -> Self {
        self.default_system_prompt = Some(prompt.into());
        self
    }

    /// Set maximum idle time.
    pub fn with_max_idle_time(mut self, duration: Duration) -> Self {
        self.max_idle_time = duration;
        self
    }

    /// Set maximum conversations.
    pub fn with_max_conversations(mut self, max: usize) -> Self {
        self.max_conversations = max;
        self
    }

    /// Create a new conversation.
    pub fn create(&self) -> Arc<Conversation> {
        let mut conversation = Conversation::new();

        if let Some(ref prompt) = self.default_system_prompt {
            conversation.system_prompt = Some(prompt.clone());
        }

        let conversation = Arc::new(conversation);
        let id = conversation.id;

        // Check capacity
        if self.conversations.len() >= self.max_conversations {
            self.cleanup_expired();
        }

        self.conversations.insert(id, conversation.clone());
        info!(conversation_id = %id, "Created new conversation");

        conversation
    }

    /// Get a conversation by ID.
    pub fn get(&self, id: &Uuid) -> ReasoningResult<Arc<Conversation>> {
        self.conversations
            .get(id)
            .map(|c| c.clone())
            .ok_or_else(|| ReasoningError::ConversationNotFound(id.to_string()))
    }

    /// Get or create a conversation.
    pub fn get_or_create(&self, id: Option<Uuid>) -> Arc<Conversation> {
        if let Some(id) = id {
            if let Some(conv) = self.conversations.get(&id) {
                return conv.clone();
            }
        }
        self.create()
    }

    /// Remove a conversation.
    pub fn remove(&self, id: &Uuid) -> bool {
        self.conversations.remove(id).is_some()
    }

    /// List all conversation IDs.
    pub fn list(&self) -> Vec<Uuid> {
        self.conversations.iter().map(|e| *e.key()).collect()
    }

    /// List conversation summaries.
    pub fn list_summaries(&self) -> Vec<ConversationSummary> {
        self.conversations
            .iter()
            .map(|e| e.value().summary())
            .collect()
    }

    /// Get active conversation count.
    pub fn count(&self) -> usize {
        self.conversations.len()
    }

    /// Cleanup expired conversations.
    pub fn cleanup_expired(&self) -> usize {
        let mut removed = 0;
        let expired: Vec<Uuid> = self
            .conversations
            .iter()
            .filter(|e| e.value().idle_time() > self.max_idle_time)
            .map(|e| *e.key())
            .collect();

        for id in expired {
            if self.conversations.remove(&id).is_some() {
                removed += 1;
                debug!(conversation_id = %id, "Removed expired conversation");
            }
        }

        if removed > 0 {
            info!(count = removed, "Cleaned up expired conversations");
        }

        removed
    }

    /// Clear all conversations.
    pub fn clear(&self) {
        self.conversations.clear();
    }
}

impl Default for ConversationManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_message_creation() {
        let msg = Message::user("Hello");
        assert_eq!(msg.role, MessageRole::User);
        assert_eq!(msg.content, "Hello");
    }

    #[test]
    fn test_conversation_basics() {
        let conv = Conversation::new().with_system_prompt("You are helpful.");

        conv.add_user_message("Hello");
        conv.add_assistant_message("Hi there!");

        assert_eq!(conv.message_count(), 2);
        assert!(conv.system_prompt.is_some());
    }

    #[test]
    fn test_conversation_trimming() {
        let conv = Conversation::new().with_max_messages(3);

        for i in 0..10 {
            conv.add_user_message(format!("Message {}", i));
        }

        assert_eq!(conv.message_count(), 3);
    }

    #[test]
    fn test_to_chat_messages() {
        let conv = Conversation::new();
        conv.add_user_message("Hello");
        conv.add_assistant_message("Hi!");

        let messages = conv.to_chat_messages();
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0].role, MessageRole::User);
        assert_eq!(messages[1].role, MessageRole::Assistant);
    }

    #[test]
    fn test_conversation_manager() {
        let manager = ConversationManager::new()
            .with_system_prompt("Test system prompt");

        let conv = manager.create();
        assert!(conv.system_prompt.is_some());

        let retrieved = manager.get(&conv.id).unwrap();
        assert_eq!(retrieved.id, conv.id);

        assert_eq!(manager.count(), 1);
    }

    #[test]
    fn test_conversation_summary() {
        let conv = Conversation::new().with_system_prompt("System");
        conv.add_user_message("Hello");

        let summary = conv.summary();
        assert_eq!(summary.message_count, 1);
        assert!(summary.has_system_prompt);
    }

    #[test]
    fn test_message_from_chat_message() {
        let chat_msg = ChatMessage::user("Test content");
        let msg: Message = chat_msg.into();

        assert_eq!(msg.role, MessageRole::User);
        assert_eq!(msg.content, "Test content");
    }
}
