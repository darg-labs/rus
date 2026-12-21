//! Experience logger for capturing learning events.
//!
//! Provides a bounded buffer with backpressure for event capture.

use crate::episode::{Episode, EpisodeBuilder, EpisodeId, EpisodeStatus, EpisodeType};
use crate::error::{LearningError, LearningResult};
use crate::event::{LearningEvent, PlanEvent, ReasoningEvent, SkillEvent};
use crate::storage::EpisodeStore;
use parking_lot::RwLock;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;
use tokio::sync::mpsc;
use tracing::{debug, info};
use uuid::Uuid;

/// Configuration for the experience logger.
#[derive(Debug, Clone)]
pub struct LoggerConfig {
    /// Robot identifier.
    pub robot_id: String,

    /// Environment name.
    pub environment: Option<String>,

    /// Event buffer size.
    pub buffer_size: usize,

    /// Whether to auto-create episodes.
    pub auto_episode: bool,

    /// Whether to log to console.
    pub console_logging: bool,

    /// Whether to redact sensitive data.
    pub redact_sensitive: bool,

    /// Maximum events per episode.
    pub max_events_per_episode: usize,
}

impl Default for LoggerConfig {
    fn default() -> Self {
        Self {
            robot_id: "unknown".to_string(),
            buffer_size: 1000,
            environment: None,
            auto_episode: true,
            console_logging: false,
            redact_sensitive: true,
            max_events_per_episode: 10000,
        }
    }
}

impl LoggerConfig {
    /// Create a new config with robot ID.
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

    /// Set buffer size.
    pub fn with_buffer_size(mut self, size: usize) -> Self {
        self.buffer_size = size;
        self
    }

    /// Enable/disable auto episode creation.
    pub fn with_auto_episode(mut self, enabled: bool) -> Self {
        self.auto_episode = enabled;
        self
    }

    /// Enable/disable console logging.
    pub fn with_console_logging(mut self, enabled: bool) -> Self {
        self.console_logging = enabled;
        self
    }
}

/// Tracking info for in-progress operations.
#[derive(Debug, Clone)]
struct OperationTracker {
    /// Start time.
    start_time: Instant,

    /// Associated episode ID.
    #[allow(dead_code)]
    episode_id: Option<EpisodeId>,
}

/// Experience logger for capturing events.
pub struct ExperienceLogger {
    /// Configuration.
    config: LoggerConfig,

    /// Episode store.
    store: Option<Arc<EpisodeStore>>,

    /// Active episodes.
    active_episodes: Arc<RwLock<HashMap<EpisodeId, Episode>>>,

    /// In-progress skill invocations.
    skill_trackers: Arc<RwLock<HashMap<Uuid, OperationTracker>>>,

    /// In-progress plan executions.
    plan_trackers: Arc<RwLock<HashMap<Uuid, OperationTracker>>>,

    /// Event sender.
    event_tx: mpsc::Sender<LearningEvent>,

    /// Event receiver (kept alive to prevent channel closure).
    #[allow(dead_code)]
    event_rx: Arc<RwLock<mpsc::Receiver<LearningEvent>>>,

    /// Current default episode.
    current_episode: Arc<RwLock<Option<EpisodeId>>>,
}

impl ExperienceLogger {
    /// Create a new experience logger.
    pub fn new(config: LoggerConfig) -> Self {
        let (event_tx, event_rx) = mpsc::channel(config.buffer_size);

        Self {
            config,
            store: None,
            active_episodes: Arc::new(RwLock::new(HashMap::new())),
            skill_trackers: Arc::new(RwLock::new(HashMap::new())),
            plan_trackers: Arc::new(RwLock::new(HashMap::new())),
            event_tx,
            event_rx: Arc::new(RwLock::new(event_rx)),
            current_episode: Arc::new(RwLock::new(None)),
        }
    }

    /// Create with a store.
    pub fn with_store(mut self, store: Arc<EpisodeStore>) -> Self {
        self.store = Some(store);
        self
    }

    /// Start a new episode.
    pub fn start_episode(&self, episode_type: EpisodeType, task: Option<&str>) -> EpisodeId {
        let mut builder = match episode_type {
            EpisodeType::SkillExecution => EpisodeBuilder::skill_execution(),
            EpisodeType::PlanExecution => EpisodeBuilder::plan_execution(),
            EpisodeType::ReasoningSession => EpisodeBuilder::reasoning_session(),
            _ => EpisodeBuilder::new(episode_type),
        };

        builder = builder.robot_id(&self.config.robot_id);

        if let Some(ref env) = self.config.environment {
            builder = builder.environment(env);
        }

        if let Some(t) = task {
            builder = builder.task(t);
        }

        let episode = builder.build();
        let id = episode.id;

        self.active_episodes.write().insert(id, episode);
        *self.current_episode.write() = Some(id);

        debug!(episode_id = %id, "Started new episode");
        id
    }

    /// End an episode.
    pub async fn end_episode(&self, id: &EpisodeId, status: EpisodeStatus) -> LearningResult<()> {
        // Release the map lock before awaiting the store.
        let removed = self.active_episodes.write().remove(id);

        if let Some(mut episode) = removed {
            episode.complete(status);

            // Store if we have a store
            if let Some(ref store) = self.store {
                store.store(&episode).await?;
            }

            // Clear current episode if it matches
            let mut current = self.current_episode.write();
            if *current == Some(*id) {
                *current = None;
            }

            info!(episode_id = %id, status = ?status, "Ended episode");
        }

        Ok(())
    }

    /// Get current episode ID.
    pub fn current_episode(&self) -> Option<EpisodeId> {
        *self.current_episode.read()
    }

    /// Get or create current episode.
    fn get_or_create_episode(&self, episode_type: EpisodeType) -> EpisodeId {
        if let Some(id) = self.current_episode() {
            return id;
        }

        if self.config.auto_episode {
            self.start_episode(episode_type, None)
        } else {
            // Create a temporary episode
            let episode = EpisodeBuilder::new(episode_type)
                .robot_id(&self.config.robot_id)
                .build();
            let id = episode.id;
            self.active_episodes.write().insert(id, episode);
            id
        }
    }

    /// Log a generic event.
    pub async fn log(&self, event: LearningEvent) -> LearningResult<()> {
        if self.config.console_logging {
            debug!(event = ?event.category(), id = %event.id(), "Learning event");
        }

        // Add to current episode
        let episode_id = self.current_episode();
        if let Some(id) = episode_id {
            if let Some(episode) = self.active_episodes.write().get_mut(&id) {
                episode.add_event(event.clone());
            }
        }

        // Try to send to channel
        if self.event_tx.try_send(event).is_err() {
            return Err(LearningError::BufferFull);
        }

        Ok(())
    }

    /// Log skill execution start.
    pub async fn log_skill_start(
        &self,
        invocation_id: Uuid,
        skill_name: &str,
        input: Option<serde_json::Value>,
    ) -> LearningResult<()> {
        let episode_id = self.get_or_create_episode(EpisodeType::SkillExecution);

        // Track start time
        self.skill_trackers.write().insert(
            invocation_id,
            OperationTracker {
                start_time: Instant::now(),
                episode_id: Some(episode_id),
            },
        );

        // Optionally redact input
        let input = if self.config.redact_sensitive {
            input.map(|v| self.redact_sensitive_fields(v))
        } else {
            input
        };

        let event = LearningEvent::Skill(SkillEvent::started(invocation_id, skill_name, input));
        self.log(event).await
    }

    /// Log skill execution completion.
    pub async fn log_skill_complete(
        &self,
        invocation_id: Uuid,
        skill_name: &str,
        output: serde_json::Value,
    ) -> LearningResult<()> {
        let duration_ms = self
            .skill_trackers
            .write()
            .remove(&invocation_id)
            .map(|t| t.start_time.elapsed().as_millis() as u64)
            .unwrap_or(0);

        let event = LearningEvent::Skill(SkillEvent::completed(
            invocation_id,
            skill_name,
            output,
            duration_ms,
        ));
        self.log(event).await
    }

    /// Log skill execution failure.
    pub async fn log_skill_failed(
        &self,
        invocation_id: Uuid,
        skill_name: &str,
        error: &str,
    ) -> LearningResult<()> {
        let duration_ms = self
            .skill_trackers
            .write()
            .remove(&invocation_id)
            .map(|t| t.start_time.elapsed().as_millis() as u64)
            .unwrap_or(0);

        let event = LearningEvent::Skill(SkillEvent::failed(
            invocation_id,
            skill_name,
            error,
            duration_ms,
        ));
        self.log(event).await
    }

    /// Log plan execution start.
    pub async fn log_plan_start(
        &self,
        plan_id: Uuid,
        plan_name: &str,
        total_steps: usize,
    ) -> LearningResult<()> {
        let episode_id = self.get_or_create_episode(EpisodeType::PlanExecution);

        self.plan_trackers.write().insert(
            plan_id,
            OperationTracker {
                start_time: Instant::now(),
                episode_id: Some(episode_id),
            },
        );

        let event = LearningEvent::Plan(PlanEvent::started(plan_id, plan_name, total_steps));
        self.log(event).await
    }

    /// Log plan step start.
    pub async fn log_plan_step_start(
        &self,
        plan_id: Uuid,
        plan_name: &str,
        step_id: &str,
    ) -> LearningResult<()> {
        let event = LearningEvent::Plan(PlanEvent::step_started(plan_id, plan_name, step_id));
        self.log(event).await
    }

    /// Log plan completion.
    pub async fn log_plan_complete(&self, plan_id: Uuid, plan_name: &str) -> LearningResult<()> {
        let duration_ms = self
            .plan_trackers
            .write()
            .remove(&plan_id)
            .map(|t| t.start_time.elapsed().as_millis() as u64)
            .unwrap_or(0);

        let event = LearningEvent::Plan(PlanEvent::completed(plan_id, plan_name, duration_ms));
        self.log(event).await?;

        // End the episode
        if let Some(ep_id) = self.current_episode() {
            self.end_episode(&ep_id, EpisodeStatus::Succeeded).await?;
        }

        Ok(())
    }

    /// Log plan failure.
    pub async fn log_plan_failed(
        &self,
        plan_id: Uuid,
        plan_name: &str,
        error: &str,
    ) -> LearningResult<()> {
        let duration_ms = self
            .plan_trackers
            .write()
            .remove(&plan_id)
            .map(|t| t.start_time.elapsed().as_millis() as u64)
            .unwrap_or(0);

        let event = LearningEvent::Plan(PlanEvent::failed(plan_id, plan_name, error, duration_ms));
        self.log(event).await?;

        // End the episode
        if let Some(ep_id) = self.current_episode() {
            self.end_episode(&ep_id, EpisodeStatus::Failed).await?;
        }

        Ok(())
    }

    /// Log reasoning start.
    pub async fn log_reasoning_start(
        &self,
        conversation_id: Option<Uuid>,
        user_input: Option<&str>,
    ) -> LearningResult<()> {
        let input = if self.config.redact_sensitive {
            user_input.map(|_s| "[REDACTED]".to_string())
        } else {
            user_input.map(|s| s.to_string())
        };

        let event = LearningEvent::Reasoning(ReasoningEvent::started(conversation_id, input));
        self.log(event).await
    }

    /// Redact sensitive fields from JSON.
    fn redact_sensitive_fields(&self, mut value: serde_json::Value) -> serde_json::Value {
        if let serde_json::Value::Object(ref mut map) = value {
            let sensitive_keys = ["password", "token", "secret", "key", "credential", "auth"];

            for key in map.keys().cloned().collect::<Vec<_>>() {
                let lower_key = key.to_lowercase();
                if sensitive_keys.iter().any(|s| lower_key.contains(s)) {
                    map.insert(key, serde_json::Value::String("[REDACTED]".to_string()));
                }
            }
        }
        value
    }

    /// Get statistics about current logging state.
    pub fn stats(&self) -> LoggerStats {
        LoggerStats {
            active_episodes: self.active_episodes.read().len(),
            tracked_skills: self.skill_trackers.read().len(),
            tracked_plans: self.plan_trackers.read().len(),
        }
    }

    /// Flush all pending episodes to storage.
    pub async fn flush(&self) -> LearningResult<()> {
        let episode_ids: Vec<_> = self.active_episodes.read().keys().cloned().collect();

        for id in episode_ids {
            self.end_episode(&id, EpisodeStatus::Cancelled).await?;
        }

        Ok(())
    }
}

/// Statistics about the logger state.
#[derive(Debug, Clone)]
pub struct LoggerStats {
    /// Number of active episodes.
    pub active_episodes: usize,

    /// Number of tracked skill invocations.
    pub tracked_skills: usize,

    /// Number of tracked plan executions.
    pub tracked_plans: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_logger_config() {
        let config = LoggerConfig::new("robot_001")
            .with_environment("test_env")
            .with_buffer_size(500);

        assert_eq!(config.robot_id, "robot_001");
        assert_eq!(config.environment, Some("test_env".to_string()));
        assert_eq!(config.buffer_size, 500);
    }

    #[tokio::test]
    async fn test_logger_creation() {
        let config = LoggerConfig::new("test");
        let logger = ExperienceLogger::new(config);

        assert!(logger.current_episode().is_none());
    }

    #[tokio::test]
    async fn test_start_episode() {
        let config = LoggerConfig::new("test").with_auto_episode(false);
        let logger = ExperienceLogger::new(config);

        let id = logger.start_episode(EpisodeType::SkillExecution, Some("test task"));

        assert!(logger.current_episode().is_some());
        assert_eq!(logger.current_episode(), Some(id));
    }

    #[tokio::test]
    async fn test_log_skill_events() {
        let config = LoggerConfig::new("test");
        let logger = ExperienceLogger::new(config);

        let inv_id = Uuid::new_v4();

        logger
            .log_skill_start(inv_id, "test_skill", Some(serde_json::json!({"x": 1})))
            .await
            .unwrap();

        logger
            .log_skill_complete(inv_id, "test_skill", serde_json::json!({"success": true}))
            .await
            .unwrap();

        // Check that episode was created
        assert!(logger.current_episode().is_some());
    }

    #[tokio::test]
    async fn test_log_plan_events() {
        let config = LoggerConfig::new("test");
        let logger = ExperienceLogger::new(config);

        let plan_id = Uuid::new_v4();

        logger
            .log_plan_start(plan_id, "test_plan", 3)
            .await
            .unwrap();

        logger
            .log_plan_step_start(plan_id, "test_plan", "step_1")
            .await
            .unwrap();

        logger
            .log_plan_complete(plan_id, "test_plan")
            .await
            .unwrap();

        // Episode should be ended after plan completes
        assert!(logger.current_episode().is_none());
    }

    #[tokio::test]
    async fn test_sensitive_redaction() {
        let config = LoggerConfig::new("test").with_auto_episode(false);
        let logger = ExperienceLogger::new(config);

        let input = serde_json::json!({
            "name": "test",
            "password": "secret123",
            "api_token": "xyz"
        });

        let redacted = logger.redact_sensitive_fields(input);
        let obj = redacted.as_object().unwrap();

        assert_eq!(obj.get("name").unwrap(), "test");
        assert_eq!(obj.get("password").unwrap(), "[REDACTED]");
        assert_eq!(obj.get("api_token").unwrap(), "[REDACTED]");
    }

    #[tokio::test]
    async fn test_logger_stats() {
        let config = LoggerConfig::new("test");
        let logger = ExperienceLogger::new(config);

        logger.start_episode(EpisodeType::SkillExecution, None);

        let stats = logger.stats();
        assert_eq!(stats.active_episodes, 1);
    }

    #[tokio::test]
    async fn test_flush() {
        let config = LoggerConfig::new("test");
        let logger = ExperienceLogger::new(config);

        logger.start_episode(EpisodeType::SkillExecution, None);
        logger.start_episode(EpisodeType::PlanExecution, None);

        logger.flush().await.unwrap();

        assert!(logger.active_episodes.read().is_empty());
    }
}
