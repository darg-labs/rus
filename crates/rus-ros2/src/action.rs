//! ROS 2 action server support.
//!
//! Maps internal skills to ROS 2 actions with full goal/feedback/result semantics.

use crate::types::GoalStatus;
use crate::qos::QosProfile;
use crate::{Ros2Error, Ros2Result};
use async_trait::async_trait;
use dashmap::DashMap;
use parking_lot::RwLock;
use serde::{de::DeserializeOwned, Serialize};
use std::sync::Arc;
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio_util::sync::CancellationToken;
use tracing::{debug, error, info, warn};
use uuid::Uuid;

/// Goal ID type.
pub type GoalId = Uuid;

/// Action goal state.
#[derive(Debug, Clone)]
pub struct GoalHandle {
    /// Unique goal ID.
    pub id: GoalId,
    /// Goal data.
    pub goal: serde_json::Value,
    /// Current status.
    status: Arc<RwLock<GoalStatus>>,
    /// Cancellation token.
    cancel_token: CancellationToken,
    /// Feedback sender.
    feedback_tx: broadcast::Sender<serde_json::Value>,
}

impl GoalHandle {
    /// Create a new goal handle.
    fn new(goal: serde_json::Value) -> Self {
        let (feedback_tx, _) = broadcast::channel(16);
        Self {
            id: Uuid::new_v4(),
            goal,
            status: Arc::new(RwLock::new(GoalStatus::Accepted)),
            cancel_token: CancellationToken::new(),
            feedback_tx,
        }
    }

    /// Get the current goal status.
    pub fn status(&self) -> GoalStatus {
        *self.status.read()
    }

    /// Set the goal status.
    pub fn set_status(&self, status: GoalStatus) {
        *self.status.write() = status;
    }

    /// Check if cancellation was requested.
    pub fn is_cancelled(&self) -> bool {
        self.cancel_token.is_cancelled()
    }

    /// Get the cancellation token.
    pub fn cancel_token(&self) -> &CancellationToken {
        &self.cancel_token
    }

    /// Request cancellation.
    pub fn cancel(&self) {
        self.cancel_token.cancel();
        self.set_status(GoalStatus::Canceling);
    }

    /// Publish feedback.
    pub fn publish_feedback(&self, feedback: serde_json::Value) {
        let _ = self.feedback_tx.send(feedback);
    }

    /// Subscribe to feedback.
    pub fn subscribe_feedback(&self) -> broadcast::Receiver<serde_json::Value> {
        self.feedback_tx.subscribe()
    }

    /// Mark as succeeded with a result.
    pub fn succeed(&self, _result: serde_json::Value) {
        self.set_status(GoalStatus::Succeeded);
    }

    /// Mark as aborted with an error.
    pub fn abort(&self, _error: &str) {
        self.set_status(GoalStatus::Aborted);
    }
}

/// Action execution handler trait.
#[async_trait]
pub trait ActionHandler: Send + Sync + 'static {
    /// Goal type name.
    fn goal_type(&self) -> &'static str;

    /// Feedback type name.
    fn feedback_type(&self) -> &'static str;

    /// Result type name.
    fn result_type(&self) -> &'static str;

    /// Execute the action.
    async fn execute(&self, goal: GoalHandle) -> Ros2Result<serde_json::Value>;

    /// Check if a goal should be accepted.
    fn should_accept(&self, _goal: &serde_json::Value) -> bool {
        true
    }
}

/// Configuration for an action server.
#[derive(Debug, Clone)]
pub struct ActionConfig {
    /// Internal action/skill name.
    pub internal_name: String,
    /// ROS action name.
    pub ros_name: String,
    /// ROS action type (e.g., "nav2_msgs/action/NavigateToPose").
    pub ros_type: String,
    /// QoS profile for goal/result.
    pub qos: QosProfile,
    /// Maximum concurrent goals (0 = unlimited).
    pub max_concurrent: usize,
    /// Goal policy when a new goal arrives.
    pub goal_policy: GoalPolicy,
}

/// Policy for handling new goals when one is already executing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GoalPolicy {
    /// Reject new goals while one is executing.
    RejectNew,
    /// Queue new goals.
    Queue,
    /// Preempt (cancel) the current goal.
    #[default]
    Preempt,
}

impl ActionConfig {
    /// Create a new action config.
    pub fn new(
        internal_name: impl Into<String>,
        ros_name: impl Into<String>,
        ros_type: impl Into<String>,
    ) -> Self {
        Self {
            internal_name: internal_name.into(),
            ros_name: ros_name.into(),
            ros_type: ros_type.into(),
            qos: QosProfile::default(),
            max_concurrent: 1,
            goal_policy: GoalPolicy::default(),
        }
    }

    /// Set QoS profile.
    pub fn with_qos(mut self, qos: QosProfile) -> Self {
        self.qos = qos;
        self
    }

    /// Set goal policy.
    pub fn with_policy(mut self, policy: GoalPolicy) -> Self {
        self.goal_policy = policy;
        self
    }

    /// Set max concurrent goals.
    pub fn with_max_concurrent(mut self, max: usize) -> Self {
        self.max_concurrent = max;
        self
    }
}

/// Statistics for an action server.
#[derive(Debug, Clone, Default)]
pub struct ActionStats {
    /// Total goals received.
    pub goals_received: u64,
    /// Goals accepted.
    pub goals_accepted: u64,
    /// Goals rejected.
    pub goals_rejected: u64,
    /// Goals succeeded.
    pub goals_succeeded: u64,
    /// Goals aborted.
    pub goals_aborted: u64,
    /// Goals canceled.
    pub goals_canceled: u64,
    /// Currently active goals.
    pub active_goals: u64,
}

/// An action server instance.
pub struct ActionServer {
    config: ActionConfig,
    handler: Arc<dyn ActionHandler>,
    active_goals: DashMap<GoalId, Arc<GoalHandle>>,
    stats: RwLock<ActionStats>,
}

impl ActionServer {
    /// Create a new action server.
    pub fn new(config: ActionConfig, handler: Arc<dyn ActionHandler>) -> Self {
        Self {
            config,
            handler,
            active_goals: DashMap::new(),
            stats: RwLock::new(ActionStats::default()),
        }
    }

    /// Get the action configuration.
    pub fn config(&self) -> &ActionConfig {
        &self.config
    }

    /// Get the action statistics.
    pub fn stats(&self) -> ActionStats {
        self.stats.read().clone()
    }

    /// Get active goal count.
    pub fn active_goal_count(&self) -> usize {
        self.active_goals.len()
    }

    /// Send a goal to this action server.
    pub async fn send_goal(&self, goal: serde_json::Value) -> Ros2Result<GoalHandle> {
        self.stats.write().goals_received += 1;

        // Check acceptance
        if !self.handler.should_accept(&goal) {
            self.stats.write().goals_rejected += 1;
            return Err(Ros2Error::ActionCreationFailed("Goal rejected".to_string()));
        }

        // Check concurrent limit
        if self.config.max_concurrent > 0
            && self.active_goals.len() >= self.config.max_concurrent
        {
            match self.config.goal_policy {
                GoalPolicy::RejectNew => {
                    self.stats.write().goals_rejected += 1;
                    return Err(Ros2Error::ActionCreationFailed(
                        "Max concurrent goals reached".to_string(),
                    ));
                }
                GoalPolicy::Preempt => {
                    // Cancel existing goals
                    for entry in self.active_goals.iter() {
                        entry.value().cancel();
                    }
                }
                GoalPolicy::Queue => {
                    // In a full implementation, we'd queue the goal
                    // For now, reject
                    self.stats.write().goals_rejected += 1;
                    return Err(Ros2Error::ActionCreationFailed(
                        "Goal queuing not yet implemented".to_string(),
                    ));
                }
            }
        }

        let handle = GoalHandle::new(goal);
        let goal_id = handle.id;

        self.stats.write().goals_accepted += 1;
        self.stats.write().active_goals += 1;

        self.active_goals.insert(goal_id, Arc::new(handle.clone()));

        info!(
            action = %self.config.ros_name,
            goal_id = %goal_id,
            "Goal accepted"
        );

        Ok(handle)
    }

    /// Execute a goal.
    pub async fn execute_goal(&self, goal_handle: &GoalHandle) -> Ros2Result<serde_json::Value> {
        goal_handle.set_status(GoalStatus::Executing);

        let result = self.handler.execute(goal_handle.clone()).await;

        // Update stats based on result
        {
            let mut stats = self.stats.write();
            stats.active_goals = stats.active_goals.saturating_sub(1);

            match &result {
                Ok(_) => {
                    if goal_handle.is_cancelled() {
                        stats.goals_canceled += 1;
                        goal_handle.set_status(GoalStatus::Canceled);
                    } else {
                        stats.goals_succeeded += 1;
                        goal_handle.set_status(GoalStatus::Succeeded);
                    }
                }
                Err(_) => {
                    // Check if error was due to cancellation
                    if goal_handle.is_cancelled() {
                        stats.goals_canceled += 1;
                        goal_handle.set_status(GoalStatus::Canceled);
                    } else {
                        stats.goals_aborted += 1;
                        goal_handle.set_status(GoalStatus::Aborted);
                    }
                }
            }
        }

        // Remove from active goals
        self.active_goals.remove(&goal_handle.id);

        info!(
            action = %self.config.ros_name,
            goal_id = %goal_handle.id,
            status = %goal_handle.status(),
            "Goal completed"
        );

        result
    }

    /// Cancel a goal by ID.
    pub fn cancel_goal(&self, goal_id: GoalId) -> bool {
        if let Some(handle) = self.active_goals.get(&goal_id) {
            handle.cancel();
            info!(
                action = %self.config.ros_name,
                goal_id = %goal_id,
                "Goal cancellation requested"
            );
            true
        } else {
            false
        }
    }

    /// Cancel all active goals.
    pub fn cancel_all(&self) {
        for entry in self.active_goals.iter() {
            entry.value().cancel();
        }
        info!(
            action = %self.config.ros_name,
            count = self.active_goals.len(),
            "All goals cancelled"
        );
    }

    /// Get a goal handle by ID.
    pub fn get_goal(&self, goal_id: GoalId) -> Option<Arc<GoalHandle>> {
        self.active_goals.get(&goal_id).map(|r| r.clone())
    }

    /// List active goal IDs.
    pub fn list_active_goals(&self) -> Vec<GoalId> {
        self.active_goals.iter().map(|r| *r.key()).collect()
    }
}

impl std::fmt::Debug for ActionServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ActionServer")
            .field("ros_name", &self.config.ros_name)
            .field("ros_type", &self.config.ros_type)
            .field("active_goals", &self.active_goal_count())
            .field("stats", &self.stats())
            .finish()
    }
}

/// Manager for action servers.
pub struct ActionManager {
    servers: DashMap<String, Arc<ActionServer>>,
}

impl ActionManager {
    /// Create a new action manager.
    pub fn new() -> Self {
        Self {
            servers: DashMap::new(),
        }
    }

    /// Register an action server.
    pub fn register(
        &self,
        config: ActionConfig,
        handler: Arc<dyn ActionHandler>,
    ) -> Ros2Result<()> {
        let name = config.ros_name.clone();

        if self.servers.contains_key(&name) {
            return Err(Ros2Error::ActionCreationFailed(format!(
                "Action already registered: {}",
                name
            )));
        }

        info!(
            internal = %config.internal_name,
            ros = %config.ros_name,
            ros_type = %config.ros_type,
            "Registering action server"
        );

        let server = Arc::new(ActionServer::new(config, handler));
        self.servers.insert(name, server);
        Ok(())
    }

    /// Unregister an action server.
    pub fn unregister(&self, ros_name: &str) {
        if let Some((_, server)) = self.servers.remove(ros_name) {
            server.cancel_all();
            info!(ros_name = ros_name, "Unregistered action server");
        }
    }

    /// Get an action server by ROS name.
    pub fn get(&self, ros_name: &str) -> Option<Arc<ActionServer>> {
        self.servers.get(ros_name).map(|r| r.clone())
    }

    /// List all registered action servers.
    pub fn list(&self) -> Vec<String> {
        self.servers.iter().map(|r| r.key().clone()).collect()
    }

    /// Get the number of registered action servers.
    pub fn len(&self) -> usize {
        self.servers.len()
    }

    /// Check if empty.
    pub fn is_empty(&self) -> bool {
        self.servers.is_empty()
    }

    /// Send a goal to an action server.
    pub async fn send_goal(
        &self,
        ros_name: &str,
        goal: serde_json::Value,
    ) -> Ros2Result<GoalHandle> {
        let server = self
            .get(ros_name)
            .ok_or_else(|| Ros2Error::ActionCreationFailed(format!("Action not found: {}", ros_name)))?;

        server.send_goal(goal).await
    }

    /// Cancel all goals on all action servers.
    pub fn cancel_all(&self) {
        for server in self.servers.iter() {
            server.cancel_all();
        }
    }
}

impl Default for ActionManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestActionHandler;

    #[async_trait]
    impl ActionHandler for TestActionHandler {
        fn goal_type(&self) -> &'static str {
            "TestGoal"
        }

        fn feedback_type(&self) -> &'static str {
            "TestFeedback"
        }

        fn result_type(&self) -> &'static str {
            "TestResult"
        }

        async fn execute(&self, goal: GoalHandle) -> Ros2Result<serde_json::Value> {
            // Simulate some work
            for i in 0..5 {
                if goal.is_cancelled() {
                    return Ok(serde_json::json!({"cancelled": true}));
                }
                goal.publish_feedback(serde_json::json!({"progress": i * 20}));
                tokio::time::sleep(tokio::time::Duration::from_millis(10)).await;
            }
            Ok(serde_json::json!({"success": true}))
        }
    }

    #[tokio::test]
    async fn test_action_server() {
        let config = ActionConfig::new("test", "/test_action", "test_msgs/action/Test");
        let handler = Arc::new(TestActionHandler);
        let server = ActionServer::new(config, handler);

        // Send a goal
        let goal = serde_json::json!({"target": 10});
        let handle = server.send_goal(goal).await.unwrap();

        assert_eq!(handle.status(), GoalStatus::Accepted);
        assert_eq!(server.active_goal_count(), 1);

        // Execute
        let result = server.execute_goal(&handle).await.unwrap();
        assert_eq!(result["success"], true);
        assert_eq!(handle.status(), GoalStatus::Succeeded);
    }

    #[tokio::test]
    async fn test_action_cancellation() {
        let config = ActionConfig::new("test", "/test_action", "test_msgs/action/Test");
        let handler = Arc::new(TestActionHandler);
        let server = ActionServer::new(config, handler);

        let goal = serde_json::json!({"target": 10});
        let handle = server.send_goal(goal).await.unwrap();

        // Cancel immediately
        server.cancel_goal(handle.id);

        let result = server.execute_goal(&handle).await.unwrap();
        assert_eq!(result["cancelled"], true);
    }

    #[tokio::test]
    async fn test_action_feedback() {
        let config = ActionConfig::new("test", "/test_action", "test_msgs/action/Test");
        let handler = Arc::new(TestActionHandler);
        let server = ActionServer::new(config, handler);

        let goal = serde_json::json!({"target": 10});
        let handle = server.send_goal(goal).await.unwrap();

        let mut feedback_rx = handle.subscribe_feedback();

        // Start execution in background
        let handle_clone = handle.clone();
        let server_arc = Arc::new(server);
        let server_clone = server_arc.clone();
        let exec_task = tokio::spawn(async move {
            server_clone.execute_goal(&handle_clone).await
        });

        // Collect some feedback
        let mut feedbacks = Vec::new();
        for _ in 0..3 {
            if let Ok(fb) = tokio::time::timeout(
                tokio::time::Duration::from_millis(100),
                feedback_rx.recv(),
            )
            .await
            {
                if let Ok(fb) = fb {
                    feedbacks.push(fb);
                }
            }
        }

        let _ = exec_task.await;
        assert!(!feedbacks.is_empty());
    }

    #[test]
    fn test_action_manager() {
        let manager = ActionManager::new();

        manager
            .register(
                ActionConfig::new("test", "/test", "test_msgs/action/Test"),
                Arc::new(TestActionHandler),
            )
            .unwrap();

        assert_eq!(manager.len(), 1);
        assert!(manager.get("/test").is_some());

        // Duplicate should fail
        let result = manager.register(
            ActionConfig::new("test2", "/test", "test_msgs/action/Test"),
            Arc::new(TestActionHandler),
        );
        assert!(result.is_err());
    }

    #[test]
    fn test_goal_policy() {
        let config = ActionConfig::new("test", "/test", "test_msgs/action/Test")
            .with_policy(GoalPolicy::RejectNew)
            .with_max_concurrent(1);

        assert_eq!(config.goal_policy, GoalPolicy::RejectNew);
        assert_eq!(config.max_concurrent, 1);
    }
}
