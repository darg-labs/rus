//! Learning event types.
//!
//! Events capture what happens during robot operation for later analysis.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

/// Unique identifier for an event.
pub type EventId = Uuid;

/// A learning event that can be captured.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LearningEvent {
    /// Skill-related event.
    Skill(SkillEvent),

    /// Plan-related event.
    Plan(PlanEvent),

    /// Reasoning-related event.
    Reasoning(ReasoningEvent),

    /// Sensor observation.
    Observation(ObservationEvent),

    /// User interaction.
    Interaction(InteractionEvent),

    /// System event.
    System(SystemEvent),
}

impl LearningEvent {
    /// Get the event ID.
    pub fn id(&self) -> EventId {
        match self {
            LearningEvent::Skill(e) => e.id,
            LearningEvent::Plan(e) => e.id,
            LearningEvent::Reasoning(e) => e.id,
            LearningEvent::Observation(e) => e.id,
            LearningEvent::Interaction(e) => e.id,
            LearningEvent::System(e) => e.id,
        }
    }

    /// Get the event timestamp.
    pub fn timestamp(&self) -> DateTime<Utc> {
        match self {
            LearningEvent::Skill(e) => e.timestamp,
            LearningEvent::Plan(e) => e.timestamp,
            LearningEvent::Reasoning(e) => e.timestamp,
            LearningEvent::Observation(e) => e.timestamp,
            LearningEvent::Interaction(e) => e.timestamp,
            LearningEvent::System(e) => e.timestamp,
        }
    }

    /// Get the event category.
    pub fn category(&self) -> &'static str {
        match self {
            LearningEvent::Skill(_) => "skill",
            LearningEvent::Plan(_) => "plan",
            LearningEvent::Reasoning(_) => "reasoning",
            LearningEvent::Observation(_) => "observation",
            LearningEvent::Interaction(_) => "interaction",
            LearningEvent::System(_) => "system",
        }
    }

    /// Check if this event marks the start of something.
    pub fn is_start(&self) -> bool {
        match self {
            LearningEvent::Skill(e) => matches!(e.event_type, SkillEventType::Started),
            LearningEvent::Plan(e) => matches!(e.event_type, PlanEventType::Started),
            LearningEvent::Reasoning(e) => matches!(e.event_type, ReasoningEventType::Started),
            _ => false,
        }
    }

    /// Check if this event marks completion.
    pub fn is_completion(&self) -> bool {
        match self {
            LearningEvent::Skill(e) => matches!(
                e.event_type,
                SkillEventType::Completed | SkillEventType::Failed | SkillEventType::Cancelled
            ),
            LearningEvent::Plan(e) => matches!(
                e.event_type,
                PlanEventType::Completed | PlanEventType::Failed | PlanEventType::Cancelled
            ),
            LearningEvent::Reasoning(e) => matches!(
                e.event_type,
                ReasoningEventType::Completed | ReasoningEventType::Failed
            ),
            _ => false,
        }
    }
}

/// Event related to skill execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillEvent {
    /// Unique event ID.
    pub id: EventId,

    /// Timestamp.
    pub timestamp: DateTime<Utc>,

    /// Skill invocation ID.
    pub invocation_id: Uuid,

    /// Skill name.
    pub skill_name: String,

    /// Event type.
    pub event_type: SkillEventType,

    /// Input parameters (redacted if sensitive).
    pub input: Option<serde_json::Value>,

    /// Output result (if completed).
    pub output: Option<serde_json::Value>,

    /// Error message (if failed).
    pub error: Option<String>,

    /// Duration in milliseconds (if completed).
    pub duration_ms: Option<u64>,

    /// Additional metadata.
    pub metadata: HashMap<String, serde_json::Value>,
}

/// Type of skill event.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SkillEventType {
    /// Skill execution started.
    Started,
    /// Progress update.
    Progress,
    /// Skill completed successfully.
    Completed,
    /// Skill failed.
    Failed,
    /// Skill was cancelled.
    Cancelled,
}

impl SkillEvent {
    /// Create a new skill started event.
    pub fn started(
        invocation_id: Uuid,
        skill_name: impl Into<String>,
        input: Option<serde_json::Value>,
    ) -> Self {
        Self {
            id: Uuid::new_v4(),
            timestamp: Utc::now(),
            invocation_id,
            skill_name: skill_name.into(),
            event_type: SkillEventType::Started,
            input,
            output: None,
            error: None,
            duration_ms: None,
            metadata: HashMap::new(),
        }
    }

    /// Create a completed event.
    pub fn completed(
        invocation_id: Uuid,
        skill_name: impl Into<String>,
        output: serde_json::Value,
        duration_ms: u64,
    ) -> Self {
        Self {
            id: Uuid::new_v4(),
            timestamp: Utc::now(),
            invocation_id,
            skill_name: skill_name.into(),
            event_type: SkillEventType::Completed,
            input: None,
            output: Some(output),
            error: None,
            duration_ms: Some(duration_ms),
            metadata: HashMap::new(),
        }
    }

    /// Create a failed event.
    pub fn failed(
        invocation_id: Uuid,
        skill_name: impl Into<String>,
        error: impl Into<String>,
        duration_ms: u64,
    ) -> Self {
        Self {
            id: Uuid::new_v4(),
            timestamp: Utc::now(),
            invocation_id,
            skill_name: skill_name.into(),
            event_type: SkillEventType::Failed,
            input: None,
            output: None,
            error: Some(error.into()),
            duration_ms: Some(duration_ms),
            metadata: HashMap::new(),
        }
    }

    /// Add metadata.
    pub fn with_metadata(mut self, key: impl Into<String>, value: serde_json::Value) -> Self {
        self.metadata.insert(key.into(), value);
        self
    }
}

/// Event related to plan execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlanEvent {
    /// Unique event ID.
    pub id: EventId,

    /// Timestamp.
    pub timestamp: DateTime<Utc>,

    /// Plan ID.
    pub plan_id: Uuid,

    /// Plan name.
    pub plan_name: String,

    /// Event type.
    pub event_type: PlanEventType,

    /// Current step (if applicable).
    pub current_step: Option<String>,

    /// Total steps.
    pub total_steps: Option<usize>,

    /// Completed steps.
    pub completed_steps: Option<usize>,

    /// Error message (if failed).
    pub error: Option<String>,

    /// Duration in milliseconds.
    pub duration_ms: Option<u64>,

    /// Additional metadata.
    pub metadata: HashMap<String, serde_json::Value>,
}

/// Type of plan event.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PlanEventType {
    /// Plan execution started.
    Started,
    /// Step started.
    StepStarted,
    /// Step completed.
    StepCompleted,
    /// Step failed.
    StepFailed,
    /// Plan completed successfully.
    Completed,
    /// Plan failed.
    Failed,
    /// Plan was cancelled.
    Cancelled,
    /// Plan was paused.
    Paused,
    /// Plan was resumed.
    Resumed,
}

impl PlanEvent {
    /// Create a plan started event.
    pub fn started(plan_id: Uuid, plan_name: impl Into<String>, total_steps: usize) -> Self {
        Self {
            id: Uuid::new_v4(),
            timestamp: Utc::now(),
            plan_id,
            plan_name: plan_name.into(),
            event_type: PlanEventType::Started,
            current_step: None,
            total_steps: Some(total_steps),
            completed_steps: Some(0),
            error: None,
            duration_ms: None,
            metadata: HashMap::new(),
        }
    }

    /// Create a step started event.
    pub fn step_started(
        plan_id: Uuid,
        plan_name: impl Into<String>,
        step_id: impl Into<String>,
    ) -> Self {
        Self {
            id: Uuid::new_v4(),
            timestamp: Utc::now(),
            plan_id,
            plan_name: plan_name.into(),
            event_type: PlanEventType::StepStarted,
            current_step: Some(step_id.into()),
            total_steps: None,
            completed_steps: None,
            error: None,
            duration_ms: None,
            metadata: HashMap::new(),
        }
    }

    /// Create a plan completed event.
    pub fn completed(plan_id: Uuid, plan_name: impl Into<String>, duration_ms: u64) -> Self {
        Self {
            id: Uuid::new_v4(),
            timestamp: Utc::now(),
            plan_id,
            plan_name: plan_name.into(),
            event_type: PlanEventType::Completed,
            current_step: None,
            total_steps: None,
            completed_steps: None,
            error: None,
            duration_ms: Some(duration_ms),
            metadata: HashMap::new(),
        }
    }

    /// Create a plan failed event.
    pub fn failed(
        plan_id: Uuid,
        plan_name: impl Into<String>,
        error: impl Into<String>,
        duration_ms: u64,
    ) -> Self {
        Self {
            id: Uuid::new_v4(),
            timestamp: Utc::now(),
            plan_id,
            plan_name: plan_name.into(),
            event_type: PlanEventType::Failed,
            current_step: None,
            total_steps: None,
            completed_steps: None,
            error: Some(error.into()),
            duration_ms: Some(duration_ms),
            metadata: HashMap::new(),
        }
    }
}

/// Event related to reasoning/LLM operations.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReasoningEvent {
    /// Unique event ID.
    pub id: EventId,

    /// Timestamp.
    pub timestamp: DateTime<Utc>,

    /// Conversation ID.
    pub conversation_id: Option<Uuid>,

    /// Event type.
    pub event_type: ReasoningEventType,

    /// User input (redacted/pseudonymized).
    pub user_input: Option<String>,

    /// Model response.
    pub response: Option<String>,

    /// Model used.
    pub model: Option<String>,

    /// Token usage.
    pub tokens_used: Option<TokenUsage>,

    /// Latency in milliseconds.
    pub latency_ms: Option<u64>,

    /// Tool calls made.
    pub tool_calls: Vec<String>,

    /// Error message (if failed).
    pub error: Option<String>,

    /// Additional metadata.
    pub metadata: HashMap<String, serde_json::Value>,
}

/// Token usage statistics.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenUsage {
    /// Input tokens.
    pub input: usize,
    /// Output tokens.
    pub output: usize,
}

/// Type of reasoning event.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ReasoningEventType {
    /// Reasoning request started.
    Started,
    /// Tool call made.
    ToolCall,
    /// Reasoning completed.
    Completed,
    /// Reasoning failed.
    Failed,
}

impl ReasoningEvent {
    /// Create a reasoning started event.
    pub fn started(conversation_id: Option<Uuid>, user_input: Option<String>) -> Self {
        Self {
            id: Uuid::new_v4(),
            timestamp: Utc::now(),
            conversation_id,
            event_type: ReasoningEventType::Started,
            user_input,
            response: None,
            model: None,
            tokens_used: None,
            latency_ms: None,
            tool_calls: Vec::new(),
            error: None,
            metadata: HashMap::new(),
        }
    }

    /// Create a reasoning completed event.
    pub fn completed(
        conversation_id: Option<Uuid>,
        model: impl Into<String>,
        tokens: TokenUsage,
        latency_ms: u64,
    ) -> Self {
        Self {
            id: Uuid::new_v4(),
            timestamp: Utc::now(),
            conversation_id,
            event_type: ReasoningEventType::Completed,
            user_input: None,
            response: None,
            model: Some(model.into()),
            tokens_used: Some(tokens),
            latency_ms: Some(latency_ms),
            tool_calls: Vec::new(),
            error: None,
            metadata: HashMap::new(),
        }
    }
}

/// Sensor observation event.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObservationEvent {
    /// Unique event ID.
    pub id: EventId,

    /// Timestamp.
    pub timestamp: DateTime<Utc>,

    /// Sensor name/type.
    pub sensor: String,

    /// Observation data.
    pub data: serde_json::Value,

    /// Quality/confidence score.
    pub confidence: Option<f32>,

    /// Additional metadata.
    pub metadata: HashMap<String, serde_json::Value>,
}

/// User interaction event.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InteractionEvent {
    /// Unique event ID.
    pub id: EventId,

    /// Timestamp.
    pub timestamp: DateTime<Utc>,

    /// Interaction type.
    pub interaction_type: InteractionType,

    /// Pseudonymized user ID.
    pub user_id: Option<String>,

    /// Content (redacted if needed).
    pub content: Option<String>,

    /// Response given.
    pub response: Option<String>,

    /// Sentiment (if analyzed).
    pub sentiment: Option<f32>,

    /// Additional metadata.
    pub metadata: HashMap<String, serde_json::Value>,
}

/// Type of user interaction.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InteractionType {
    /// Voice command.
    Voice,
    /// Text input.
    Text,
    /// Gesture.
    Gesture,
    /// Button press.
    Button,
    /// Feedback (approval/rejection).
    Feedback,
}

/// System event.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemEvent {
    /// Unique event ID.
    pub id: EventId,

    /// Timestamp.
    pub timestamp: DateTime<Utc>,

    /// Event type.
    pub event_type: SystemEventType,

    /// Component name.
    pub component: String,

    /// Message.
    pub message: String,

    /// Severity level.
    pub severity: Severity,

    /// Additional metadata.
    pub metadata: HashMap<String, serde_json::Value>,
}

/// Type of system event.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SystemEventType {
    /// Component started.
    Started,
    /// Component stopped.
    Stopped,
    /// Configuration changed.
    ConfigChanged,
    /// Resource warning.
    ResourceWarning,
    /// Error occurred.
    Error,
    /// Model loaded.
    ModelLoaded,
    /// Model unloaded.
    ModelUnloaded,
}

/// Severity level.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// Debug information.
    Debug,
    /// Informational.
    Info,
    /// Warning.
    Warning,
    /// Error.
    Error,
    /// Critical.
    Critical,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_skill_event_creation() {
        let inv_id = Uuid::new_v4();
        let event = SkillEvent::started(inv_id, "navigate_to", None);

        assert_eq!(event.skill_name, "navigate_to");
        assert_eq!(event.event_type, SkillEventType::Started);
        assert_eq!(event.invocation_id, inv_id);
    }

    #[test]
    fn test_skill_event_completed() {
        let inv_id = Uuid::new_v4();
        let event = SkillEvent::completed(
            inv_id,
            "navigate_to",
            serde_json::json!({"success": true}),
            1500,
        );

        assert_eq!(event.event_type, SkillEventType::Completed);
        assert_eq!(event.duration_ms, Some(1500));
        assert!(event.output.is_some());
    }

    #[test]
    fn test_plan_event_creation() {
        let plan_id = Uuid::new_v4();
        let event = PlanEvent::started(plan_id, "fetch_object", 5);

        assert_eq!(event.plan_name, "fetch_object");
        assert_eq!(event.total_steps, Some(5));
        assert_eq!(event.completed_steps, Some(0));
    }

    #[test]
    fn test_learning_event_category() {
        let skill_event = LearningEvent::Skill(SkillEvent::started(
            Uuid::new_v4(),
            "test",
            None,
        ));
        assert_eq!(skill_event.category(), "skill");

        let plan_event = LearningEvent::Plan(PlanEvent::started(
            Uuid::new_v4(),
            "test",
            3,
        ));
        assert_eq!(plan_event.category(), "plan");
    }

    #[test]
    fn test_event_start_completion() {
        let start_event = LearningEvent::Skill(SkillEvent::started(
            Uuid::new_v4(),
            "test",
            None,
        ));
        assert!(start_event.is_start());
        assert!(!start_event.is_completion());

        let complete_event = LearningEvent::Skill(SkillEvent::completed(
            Uuid::new_v4(),
            "test",
            serde_json::json!({}),
            100,
        ));
        assert!(!complete_event.is_start());
        assert!(complete_event.is_completion());
    }
}
