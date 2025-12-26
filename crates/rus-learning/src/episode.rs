//! Episode schema for structured experience records.
//!
//! An episode represents a coherent sequence of events that form
//! a learning experience (e.g., a complete task execution).

use crate::error::{LearningError, LearningResult};
use crate::event::LearningEvent;
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use uuid::Uuid;

/// Unique identifier for an episode.
pub type EpisodeId = Uuid;

/// Status of an episode.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EpisodeStatus {
    /// Episode is in progress.
    InProgress,
    /// Episode completed successfully.
    Succeeded,
    /// Episode failed.
    Failed,
    /// Episode was cancelled.
    Cancelled,
    /// Episode timed out.
    TimedOut,
}

impl EpisodeStatus {
    /// Check if the episode is terminal (finished).
    pub fn is_terminal(&self) -> bool {
        !matches!(self, EpisodeStatus::InProgress)
    }

    /// Check if the episode was successful.
    pub fn is_success(&self) -> bool {
        matches!(self, EpisodeStatus::Succeeded)
    }
}

/// Type of episode.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum EpisodeType {
    /// Single skill execution.
    SkillExecution,
    /// Full plan execution.
    PlanExecution,
    /// Reasoning/conversation session.
    ReasoningSession,
    /// User interaction session.
    InteractionSession,
    /// Custom episode type.
    Custom,
}

/// Metadata about an episode.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EpisodeMetadata {
    /// Robot identifier.
    pub robot_id: String,

    /// Environment/location.
    pub environment: Option<String>,

    /// Task description.
    pub task: Option<String>,

    /// User ID (pseudonymized).
    pub user_id: Option<String>,

    /// Tags for categorization.
    pub tags: Vec<String>,

    /// Quality score (0.0 - 1.0).
    pub quality_score: Option<f32>,

    /// Custom properties.
    pub properties: HashMap<String, serde_json::Value>,
}

impl Default for EpisodeMetadata {
    fn default() -> Self {
        Self {
            robot_id: "unknown".to_string(),
            environment: None,
            task: None,
            user_id: None,
            tags: Vec::new(),
            quality_score: None,
            properties: HashMap::new(),
        }
    }
}

impl EpisodeMetadata {
    /// Create new metadata with robot ID.
    pub fn new(robot_id: impl Into<String>) -> Self {
        Self {
            robot_id: robot_id.into(),
            ..Default::default()
        }
    }

    /// Set environment.
    pub fn with_environment(mut self, env: impl Into<String>) -> Self {
        self.environment = Some(env.into());
        self
    }

    /// Set task.
    pub fn with_task(mut self, task: impl Into<String>) -> Self {
        self.task = Some(task.into());
        self
    }

    /// Add a tag.
    pub fn with_tag(mut self, tag: impl Into<String>) -> Self {
        self.tags.push(tag.into());
        self
    }

    /// Set quality score.
    pub fn with_quality(mut self, score: f32) -> Self {
        self.quality_score = Some(score.clamp(0.0, 1.0));
        self
    }

    /// Add a custom property.
    pub fn with_property(mut self, key: impl Into<String>, value: serde_json::Value) -> Self {
        self.properties.insert(key.into(), value);
        self
    }
}

/// Summary statistics for an episode.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct EpisodeSummary {
    /// Total number of events.
    pub event_count: usize,

    /// Number of skills executed.
    pub skill_count: usize,

    /// Number of successful skills.
    pub successful_skills: usize,

    /// Number of failed skills.
    pub failed_skills: usize,

    /// Number of tool calls.
    pub tool_calls: usize,

    /// Total tokens used.
    pub total_tokens: usize,

    /// Average latency in milliseconds.
    pub avg_latency_ms: Option<f64>,
}

/// A complete episode record.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Episode {
    /// Unique episode ID.
    pub id: EpisodeId,

    /// Episode type.
    pub episode_type: EpisodeType,

    /// Current status.
    pub status: EpisodeStatus,

    /// Start timestamp.
    pub started_at: DateTime<Utc>,

    /// End timestamp (if finished).
    pub ended_at: Option<DateTime<Utc>>,

    /// Events in the episode.
    pub events: Vec<LearningEvent>,

    /// Metadata.
    pub metadata: EpisodeMetadata,

    /// Summary statistics.
    pub summary: EpisodeSummary,

    /// Schema version for compatibility.
    pub schema_version: String,
}

impl Episode {
    /// Create a new episode.
    pub fn new(episode_type: EpisodeType, metadata: EpisodeMetadata) -> Self {
        Self {
            id: Uuid::new_v4(),
            episode_type,
            status: EpisodeStatus::InProgress,
            started_at: Utc::now(),
            ended_at: None,
            events: Vec::new(),
            metadata,
            summary: EpisodeSummary::default(),
            schema_version: "1.0".to_string(),
        }
    }

    /// Add an event to the episode.
    pub fn add_event(&mut self, event: LearningEvent) {
        self.update_summary(&event);
        self.events.push(event);
    }

    /// Update summary statistics based on an event.
    fn update_summary(&mut self, event: &LearningEvent) {
        self.summary.event_count += 1;

        match event {
            LearningEvent::Skill(e) => {
                match e.event_type {
                    crate::event::SkillEventType::Started => {
                        self.summary.skill_count += 1;
                    }
                    crate::event::SkillEventType::Completed => {
                        self.summary.successful_skills += 1;
                    }
                    crate::event::SkillEventType::Failed => {
                        self.summary.failed_skills += 1;
                    }
                    _ => {}
                }
            }
            LearningEvent::Reasoning(e) => {
                if let Some(ref tokens) = e.tokens_used {
                    self.summary.total_tokens += tokens.input + tokens.output;
                }
                self.summary.tool_calls += e.tool_calls.len();
            }
            _ => {}
        }
    }

    /// Mark the episode as completed.
    pub fn complete(&mut self, status: EpisodeStatus) {
        self.status = status;
        self.ended_at = Some(Utc::now());
        self.compute_final_summary();
    }

    /// Compute final summary statistics.
    fn compute_final_summary(&mut self) {
        // Calculate average latency from skill events
        let latencies: Vec<u64> = self
            .events
            .iter()
            .filter_map(|e| {
                if let LearningEvent::Skill(se) = e {
                    se.duration_ms
                } else {
                    None
                }
            })
            .collect();

        if !latencies.is_empty() {
            let sum: u64 = latencies.iter().sum();
            self.summary.avg_latency_ms = Some(sum as f64 / latencies.len() as f64);
        }
    }

    /// Get episode duration.
    pub fn duration(&self) -> Option<Duration> {
        self.ended_at.map(|end| end - self.started_at)
    }

    /// Get duration in milliseconds.
    pub fn duration_ms(&self) -> Option<i64> {
        self.duration().map(|d| d.num_milliseconds())
    }

    /// Check if the episode is still in progress.
    pub fn is_in_progress(&self) -> bool {
        self.status == EpisodeStatus::InProgress
    }

    /// Validate the episode.
    pub fn validate(&self) -> LearningResult<()> {
        if self.events.is_empty() && self.status.is_terminal() {
            return Err(LearningError::invalid_episode(
                "Terminal episode has no events",
            ));
        }

        if self.metadata.robot_id.is_empty() {
            return Err(LearningError::invalid_episode("Robot ID is required"));
        }

        Ok(())
    }

    /// Pseudonymize sensitive data for export.
    pub fn pseudonymize(&mut self) {
        // Hash user ID if present
        if let Some(ref user_id) = self.metadata.user_id {
            use sha2::{Sha256, Digest};
            let mut hasher = Sha256::new();
            hasher.update(user_id.as_bytes());
            self.metadata.user_id = Some(hex::encode(&hasher.finalize()[..8]));
        }

        // Redact sensitive content from events
        for event in &mut self.events {
            if let LearningEvent::Interaction(ref mut ie) = event {
                ie.content = ie.content.as_ref().map(|_| "[REDACTED]".to_string());
            }
        }
    }

    /// Convert to JSON.
    pub fn to_json(&self) -> LearningResult<String> {
        serde_json::to_string_pretty(self).map_err(Into::into)
    }

    /// Parse from JSON.
    pub fn from_json(json: &str) -> LearningResult<Self> {
        serde_json::from_str(json).map_err(Into::into)
    }
}

/// Builder for episodes.
pub struct EpisodeBuilder {
    episode_type: EpisodeType,
    metadata: EpisodeMetadata,
}

impl EpisodeBuilder {
    /// Create a new builder.
    pub fn new(episode_type: EpisodeType) -> Self {
        Self {
            episode_type,
            metadata: EpisodeMetadata::default(),
        }
    }

    /// Create a skill execution episode builder.
    pub fn skill_execution() -> Self {
        Self::new(EpisodeType::SkillExecution)
    }

    /// Create a plan execution episode builder.
    pub fn plan_execution() -> Self {
        Self::new(EpisodeType::PlanExecution)
    }

    /// Create a reasoning session episode builder.
    pub fn reasoning_session() -> Self {
        Self::new(EpisodeType::ReasoningSession)
    }

    /// Set robot ID.
    pub fn robot_id(mut self, id: impl Into<String>) -> Self {
        self.metadata.robot_id = id.into();
        self
    }

    /// Set environment.
    pub fn environment(mut self, env: impl Into<String>) -> Self {
        self.metadata.environment = Some(env.into());
        self
    }

    /// Set task.
    pub fn task(mut self, task: impl Into<String>) -> Self {
        self.metadata.task = Some(task.into());
        self
    }

    /// Add a tag.
    pub fn tag(mut self, tag: impl Into<String>) -> Self {
        self.metadata.tags.push(tag.into());
        self
    }

    /// Set metadata.
    pub fn metadata(mut self, metadata: EpisodeMetadata) -> Self {
        self.metadata = metadata;
        self
    }

    /// Build the episode.
    pub fn build(self) -> Episode {
        Episode::new(self.episode_type, self.metadata)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::SkillEvent;

    #[test]
    fn test_episode_creation() {
        let metadata = EpisodeMetadata::new("robot_001")
            .with_environment("kitchen")
            .with_task("fetch cup");

        let episode = Episode::new(EpisodeType::SkillExecution, metadata);

        assert_eq!(episode.status, EpisodeStatus::InProgress);
        assert!(episode.events.is_empty());
        assert!(episode.is_in_progress());
    }

    #[test]
    fn test_episode_builder() {
        let episode = EpisodeBuilder::skill_execution()
            .robot_id("robot_001")
            .environment("kitchen")
            .task("navigate")
            .tag("navigation")
            .build();

        assert_eq!(episode.episode_type, EpisodeType::SkillExecution);
        assert_eq!(episode.metadata.robot_id, "robot_001");
        assert_eq!(episode.metadata.environment, Some("kitchen".to_string()));
    }

    #[test]
    fn test_episode_add_event() {
        let mut episode = EpisodeBuilder::skill_execution()
            .robot_id("test")
            .build();

        let event = LearningEvent::Skill(SkillEvent::started(
            Uuid::new_v4(),
            "navigate_to",
            None,
        ));
        episode.add_event(event);

        assert_eq!(episode.events.len(), 1);
        assert_eq!(episode.summary.event_count, 1);
        assert_eq!(episode.summary.skill_count, 1);
    }

    #[test]
    fn test_episode_completion() {
        let mut episode = EpisodeBuilder::skill_execution()
            .robot_id("test")
            .build();

        // Add some events
        let inv_id = Uuid::new_v4();
        episode.add_event(LearningEvent::Skill(SkillEvent::started(
            inv_id,
            "test",
            None,
        )));
        episode.add_event(LearningEvent::Skill(SkillEvent::completed(
            inv_id,
            "test",
            serde_json::json!({}),
            100,
        )));

        episode.complete(EpisodeStatus::Succeeded);

        assert_eq!(episode.status, EpisodeStatus::Succeeded);
        assert!(episode.ended_at.is_some());
        assert!(!episode.is_in_progress());
    }

    #[test]
    fn test_episode_duration() {
        let mut episode = EpisodeBuilder::skill_execution()
            .robot_id("test")
            .build();

        // Simulate some time passing
        episode.ended_at = Some(episode.started_at + Duration::milliseconds(500));

        assert!(episode.duration().is_some());
        assert_eq!(episode.duration_ms(), Some(500));
    }

    #[test]
    fn test_episode_status() {
        assert!(!EpisodeStatus::InProgress.is_terminal());
        assert!(EpisodeStatus::Succeeded.is_terminal());
        assert!(EpisodeStatus::Failed.is_terminal());
        assert!(EpisodeStatus::Succeeded.is_success());
        assert!(!EpisodeStatus::Failed.is_success());
    }

    #[test]
    fn test_episode_serialization() {
        let episode = EpisodeBuilder::skill_execution()
            .robot_id("test")
            .environment("test_env")
            .build();

        let json = episode.to_json().unwrap();
        let parsed = Episode::from_json(&json).unwrap();

        assert_eq!(parsed.id, episode.id);
        assert_eq!(parsed.metadata.robot_id, episode.metadata.robot_id);
    }

    #[test]
    fn test_episode_pseudonymization() {
        let mut episode = EpisodeBuilder::skill_execution()
            .robot_id("test")
            .build();

        episode.metadata.user_id = Some("john_doe".to_string());
        episode.pseudonymize();

        // User ID should be hashed
        assert!(episode.metadata.user_id.is_some());
        assert_ne!(episode.metadata.user_id.as_ref().unwrap(), "john_doe");
    }

    #[test]
    fn test_episode_validation() {
        let mut episode = EpisodeBuilder::skill_execution()
            .robot_id("test")
            .build();

        // In progress episode with no events is ok
        assert!(episode.validate().is_ok());

        // Terminal episode with no events is invalid
        episode.complete(EpisodeStatus::Succeeded);
        assert!(episode.validate().is_err());
    }
}
