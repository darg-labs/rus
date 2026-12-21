//! Skill execution handle for tracking and control.

use crate::error::SkillError;
use crate::types::SkillId;
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::{broadcast, oneshot};

/// Status of a skill execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillStatus {
    /// Skill is pending execution.
    Pending,
    /// Skill is currently executing.
    Running,
    /// Skill completed successfully.
    Succeeded,
    /// Skill failed with an error.
    Failed,
    /// Skill was cancelled.
    Cancelled,
    /// Skill timed out.
    TimedOut,
}

impl SkillStatus {
    /// Check if the skill is still active.
    pub fn is_active(&self) -> bool {
        matches!(self, SkillStatus::Pending | SkillStatus::Running)
    }

    /// Check if the skill has completed (success or failure).
    pub fn is_complete(&self) -> bool {
        !self.is_active()
    }

    /// Check if the skill completed successfully.
    pub fn is_success(&self) -> bool {
        matches!(self, SkillStatus::Succeeded)
    }
}

impl std::fmt::Display for SkillStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SkillStatus::Pending => write!(f, "pending"),
            SkillStatus::Running => write!(f, "running"),
            SkillStatus::Succeeded => write!(f, "succeeded"),
            SkillStatus::Failed => write!(f, "failed"),
            SkillStatus::Cancelled => write!(f, "cancelled"),
            SkillStatus::TimedOut => write!(f, "timed_out"),
        }
    }
}

/// Handle for tracking and controlling skill execution.
#[derive(Clone)]
pub struct SkillHandle {
    /// Unique execution ID.
    id: SkillId,

    /// Skill name.
    skill_name: String,

    /// Current status.
    status: Arc<RwLock<SkillStatus>>,

    /// Cancellation sender.
    cancel_tx: Arc<RwLock<Option<oneshot::Sender<()>>>>,

    /// Feedback receiver.
    feedback_tx: broadcast::Sender<serde_json::Value>,

    /// Result receiver.
    #[allow(clippy::type_complexity)]
    result_rx: Arc<RwLock<Option<oneshot::Receiver<Result<serde_json::Value, SkillError>>>>>,

    /// Start time.
    start_time: std::time::Instant,

    /// Completion time.
    end_time: Arc<RwLock<Option<std::time::Instant>>>,
}

impl SkillHandle {
    /// Create a new skill handle.
    pub fn new(skill_name: impl Into<String>) -> (Self, SkillHandleInner) {
        let id = uuid::Uuid::new_v4();
        let (feedback_tx, _) = broadcast::channel(16);
        let (cancel_tx, cancel_rx) = oneshot::channel();
        let (result_tx, result_rx) = oneshot::channel();

        let handle = Self {
            id,
            skill_name: skill_name.into(),
            status: Arc::new(RwLock::new(SkillStatus::Pending)),
            cancel_tx: Arc::new(RwLock::new(Some(cancel_tx))),
            feedback_tx: feedback_tx.clone(),
            result_rx: Arc::new(RwLock::new(Some(result_rx))),
            start_time: std::time::Instant::now(),
            end_time: Arc::new(RwLock::new(None)),
        };

        let inner = SkillHandleInner {
            id,
            status: handle.status.clone(),
            feedback_tx,
            cancel_rx,
            result_tx: Some(result_tx),
            end_time: handle.end_time.clone(),
        };

        (handle, inner)
    }

    /// Get the execution ID.
    pub fn id(&self) -> SkillId {
        self.id
    }

    /// Get the skill name.
    pub fn skill_name(&self) -> &str {
        &self.skill_name
    }

    /// Get the current status.
    pub fn status(&self) -> SkillStatus {
        *self.status.read()
    }

    /// Check if the skill is still active.
    pub fn is_active(&self) -> bool {
        self.status().is_active()
    }

    /// Check if the skill has completed.
    pub fn is_complete(&self) -> bool {
        self.status().is_complete()
    }

    /// Request cancellation.
    pub fn cancel(&self) {
        if let Some(tx) = self.cancel_tx.write().take() {
            let _ = tx.send(());
        }
    }

    /// Subscribe to feedback updates.
    pub fn subscribe_feedback(&self) -> broadcast::Receiver<serde_json::Value> {
        self.feedback_tx.subscribe()
    }

    /// Wait for completion and get the result.
    pub async fn wait(self) -> Result<serde_json::Value, SkillError> {
        let rx = self.result_rx.write().take();
        if let Some(rx) = rx {
            match rx.await {
                Ok(result) => result,
                Err(_) => Err(SkillError::Internal("Result channel closed".to_string())),
            }
        } else {
            Err(SkillError::Internal("Result already consumed".to_string()))
        }
    }

    /// Get elapsed time.
    pub fn elapsed(&self) -> std::time::Duration {
        if let Some(end) = *self.end_time.read() {
            end - self.start_time
        } else {
            self.start_time.elapsed()
        }
    }

    /// Get execution summary.
    pub fn summary(&self) -> SkillExecutionSummary {
        SkillExecutionSummary {
            id: self.id,
            skill_name: self.skill_name.clone(),
            status: self.status(),
            elapsed: self.elapsed(),
        }
    }
}

impl std::fmt::Debug for SkillHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SkillHandle")
            .field("id", &self.id)
            .field("skill_name", &self.skill_name)
            .field("status", &self.status())
            .field("elapsed", &self.elapsed())
            .finish()
    }
}

/// Internal handle for the executor to update status.
pub struct SkillHandleInner {
    /// Execution ID.
    pub id: SkillId,

    /// Status reference.
    status: Arc<RwLock<SkillStatus>>,

    /// Feedback sender.
    feedback_tx: broadcast::Sender<serde_json::Value>,

    /// Cancellation receiver.
    cancel_rx: oneshot::Receiver<()>,

    /// Result sender.
    result_tx: Option<oneshot::Sender<Result<serde_json::Value, SkillError>>>,

    /// End time reference.
    end_time: Arc<RwLock<Option<std::time::Instant>>>,
}

impl SkillHandleInner {
    /// Set the status to running.
    pub fn set_running(&self) {
        *self.status.write() = SkillStatus::Running;
    }

    /// Complete with success.
    pub fn complete_success(mut self, result: serde_json::Value) {
        *self.status.write() = SkillStatus::Succeeded;
        *self.end_time.write() = Some(std::time::Instant::now());
        if let Some(tx) = self.result_tx.take() {
            let _ = tx.send(Ok(result));
        }
    }

    /// Complete with failure.
    pub fn complete_failure(mut self, error: SkillError) {
        *self.status.write() = match &error {
            SkillError::Cancelled => SkillStatus::Cancelled,
            SkillError::Timeout(_) => SkillStatus::TimedOut,
            _ => SkillStatus::Failed,
        };
        *self.end_time.write() = Some(std::time::Instant::now());
        if let Some(tx) = self.result_tx.take() {
            let _ = tx.send(Err(error));
        }
    }

    /// Publish feedback.
    pub fn publish_feedback(&self, feedback: serde_json::Value) {
        let _ = self.feedback_tx.send(feedback);
    }

    /// Check if cancellation was requested.
    pub fn is_cancelled(&mut self) -> bool {
        match self.cancel_rx.try_recv() {
            Ok(()) => true,
            Err(oneshot::error::TryRecvError::Empty) => false,
            Err(oneshot::error::TryRecvError::Closed) => true,
        }
    }

    /// Wait for cancellation.
    pub async fn wait_for_cancellation(&mut self) {
        let _ = (&mut self.cancel_rx).await;
    }
}

/// Summary of a skill execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillExecutionSummary {
    /// Execution ID.
    pub id: SkillId,

    /// Skill name.
    pub skill_name: String,

    /// Final status.
    pub status: SkillStatus,

    /// Execution duration.
    #[serde(with = "duration_serde")]
    pub elapsed: std::time::Duration,
}

mod duration_serde {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::time::Duration;

    pub fn serialize<S>(duration: &Duration, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        duration.as_secs_f64().serialize(serializer)
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Duration, D::Error>
    where
        D: Deserializer<'de>,
    {
        let secs = f64::deserialize(deserializer)?;
        Ok(Duration::from_secs_f64(secs))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_skill_status() {
        assert!(SkillStatus::Pending.is_active());
        assert!(SkillStatus::Running.is_active());
        assert!(!SkillStatus::Succeeded.is_active());
        assert!(!SkillStatus::Failed.is_active());

        assert!(SkillStatus::Succeeded.is_success());
        assert!(!SkillStatus::Failed.is_success());
    }

    #[tokio::test]
    async fn test_handle_success() {
        let (handle, inner) = SkillHandle::new("test_skill");

        assert_eq!(handle.status(), SkillStatus::Pending);

        inner.set_running();
        assert_eq!(handle.status(), SkillStatus::Running);

        inner.complete_success(serde_json::json!({"result": "ok"}));
        assert_eq!(handle.status(), SkillStatus::Succeeded);

        let result = handle.wait().await.unwrap();
        assert_eq!(result["result"], "ok");
    }

    #[tokio::test]
    async fn test_handle_failure() {
        let (handle, inner) = SkillHandle::new("test_skill");

        inner.set_running();
        inner.complete_failure(SkillError::ExecutionFailed("oops".to_string()));

        assert_eq!(handle.status(), SkillStatus::Failed);

        let result = handle.wait().await;
        assert!(matches!(result, Err(SkillError::ExecutionFailed(_))));
    }

    #[tokio::test]
    async fn test_handle_cancellation() {
        let (handle, mut inner) = SkillHandle::new("test_skill");

        inner.set_running();
        assert!(!inner.is_cancelled());

        handle.cancel();
        assert!(inner.is_cancelled());
    }

    #[tokio::test]
    async fn test_handle_feedback() {
        let (handle, inner) = SkillHandle::new("test_skill");

        let mut rx = handle.subscribe_feedback();

        inner.publish_feedback(serde_json::json!({"progress": 0.5}));

        let feedback = rx.recv().await.unwrap();
        assert_eq!(feedback["progress"], 0.5);
    }
}
