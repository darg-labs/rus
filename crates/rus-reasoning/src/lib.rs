//! LLM-based reasoning router for the RUS runtime.
//!
//! This crate provides natural language understanding and skill execution:
//! - [`LlmProvider`] trait for integrating different LLM backends
//! - [`ReasoningRouter`] for mapping natural language to skills
//! - [`Conversation`] for multi-turn dialog management
//! - [`ToolCall`] for structured function calling
//!
//! # Architecture
//!
//! ```text
//! User Input (NL) → ReasoningRouter → LLM Provider → Tool Calls → Skill Execution
//!                         ↓                              ↓
//!                   Security Check              Skill Manager
//!                         ↓                              ↓
//!                   Audit Logging                   Results
//! ```
//!
//! # Example
//!
//! ```ignore
//! use rus_reasoning::{ReasoningRouter, MockProvider};
//! use rus_skills::SkillManager;
//!
//! let skill_manager = SkillManager::new();
//! let provider = MockProvider::new();
//! let router = ReasoningRouter::new(provider, skill_manager);
//!
//! let response = router.process("Navigate to the kitchen").await?;
//! ```

pub mod conversation;
pub mod error;
pub mod provider;
pub mod router;
pub mod security;
pub mod tools;

pub use conversation::{Conversation, ConversationManager, ConversationRole, Message};
pub use error::{ReasoningError, ReasoningResult};
pub use provider::{
    CacheMode, CachingProvider, ChatCompletion, ChatMessage, LlmConfig, LlmProvider, LlmRequest,
    LlmResponse, MessageRole, MockProvider, OllamaProvider, StreamChunk, ToolChoice,
};
pub use router::{ReasoningRouter, RouterConfig, RouterResponse};
pub use security::{ReasoningSecurityGuard, SecurityConfig, ToolCallDecision};
pub use tools::{ToolCall, ToolDefinition, ToolRegistry, ToolResult};
