//! Action compatibility tests.
//!
//! Verifies that action server behavior matches ROS 2 action semantics.
//! Reference: https://design.ros2.org/articles/actions.html

use rus_ros2::action::{ActionConfig, ActionHandler, ActionManager, ActionServer, GoalHandle, GoalPolicy};
use rus_ros2::types::GoalStatus;
use rus_ros2::Ros2Result;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;

// Test goal/result types
#[derive(Debug, Clone, Serialize, Deserialize)]
struct NavigateGoal {
    x: f64,
    y: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct NavigateResult {
    success: bool,
    final_x: f64,
    final_y: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct NavigateFeedback {
    current_x: f64,
    current_y: f64,
    progress: f64,
}

/// Simple test handler that succeeds immediately.
struct ImmediateSuccessHandler;

#[async_trait::async_trait]
impl ActionHandler for ImmediateSuccessHandler {
    fn goal_type(&self) -> &'static str {
        "NavigateGoal"
    }

    fn feedback_type(&self) -> &'static str {
        "NavigateFeedback"
    }

    fn result_type(&self) -> &'static str {
        "NavigateResult"
    }

    async fn execute(&self, goal_handle: GoalHandle) -> Ros2Result<serde_json::Value> {
        let nav_goal: NavigateGoal = serde_json::from_value(goal_handle.goal.clone()).unwrap();

        // Send feedback
        let feedback = NavigateFeedback {
            current_x: nav_goal.x,
            current_y: nav_goal.y,
            progress: 1.0,
        };
        goal_handle.publish_feedback(serde_json::to_value(&feedback).unwrap());

        // Return result
        let result = NavigateResult {
            success: true,
            final_x: nav_goal.x,
            final_y: nav_goal.y,
        };
        Ok(serde_json::to_value(result).unwrap())
    }
}

/// Handler that waits and can be cancelled.
struct CancellableHandler {
    delay_ms: u64,
}

#[async_trait::async_trait]
impl ActionHandler for CancellableHandler {
    fn goal_type(&self) -> &'static str {
        "CancellableGoal"
    }

    fn feedback_type(&self) -> &'static str {
        "CancellableFeedback"
    }

    fn result_type(&self) -> &'static str {
        "CancellableResult"
    }

    async fn execute(&self, goal_handle: GoalHandle) -> Ros2Result<serde_json::Value> {
        for i in 0..10 {
            if goal_handle.is_cancelled() {
                return Err(rus_ros2::Ros2Error::ActionCreationFailed(
                    "Cancelled".to_string(),
                ));
            }

            let feedback = serde_json::json!({ "progress": i as f64 / 10.0 });
            goal_handle.publish_feedback(feedback);

            tokio::time::sleep(Duration::from_millis(self.delay_ms)).await;
        }

        Ok(serde_json::json!({ "success": true }))
    }
}

/// Test that goals are accepted when server is ready.
#[tokio::test]
async fn test_action_goal_accepted() {
    let config = ActionConfig::new("navigate", "/navigate", "nav_msgs/action/NavigateToPose");
    let handler = Arc::new(ImmediateSuccessHandler);
    let server = ActionServer::new(config, handler);

    let goal = serde_json::json!({ "x": 1.0, "y": 2.0 });
    let handle = server.send_goal(goal).await.unwrap();

    assert!(!handle.id.is_nil());
    assert_eq!(handle.status(), GoalStatus::Accepted);
}

/// Test that goal execution produces a result.
#[tokio::test]
async fn test_action_result() {
    let config = ActionConfig::new("navigate", "/navigate", "nav_msgs/action/NavigateToPose");
    let handler = Arc::new(ImmediateSuccessHandler);
    let server = ActionServer::new(config, handler);

    let goal = serde_json::json!({ "x": 5.0, "y": 3.0 });
    let handle = server.send_goal(goal).await.unwrap();

    // Execute and wait for result
    let result = server.execute_goal(&handle).await.unwrap();
    assert_eq!(result["success"], true);
    assert_eq!(result["final_x"], 5.0);
    assert_eq!(result["final_y"], 3.0);
}

/// Test that feedback is published during execution.
#[tokio::test]
async fn test_action_feedback() {
    let config = ActionConfig::new("long_action", "/long_action", "test/action/Long");
    let handler = Arc::new(CancellableHandler { delay_ms: 10 });
    let server = Arc::new(ActionServer::new(config, handler));

    let goal = serde_json::json!({});
    let handle = server.send_goal(goal).await.unwrap();

    // Subscribe to feedback
    let mut feedback_rx = handle.subscribe_feedback();

    // Execute in background
    let server_clone = server.clone();
    let handle_clone = handle.clone();
    tokio::spawn(async move {
        let _ = server_clone.execute_goal(&handle_clone).await;
    });

    // Collect some feedback
    let mut feedback_count = 0;
    let timeout = tokio::time::timeout(Duration::from_secs(2), async {
        while let Ok(feedback) = feedback_rx.recv().await {
            feedback_count += 1;
            assert!(feedback.get("progress").is_some());
            if feedback_count >= 3 {
                break;
            }
        }
    })
    .await;

    assert!(timeout.is_ok());
    assert!(feedback_count >= 3);
}

/// Test that goals can be cancelled.
#[tokio::test]
async fn test_action_cancel() {
    let config = ActionConfig::new("cancellable", "/cancellable", "test/action/Cancellable");
    let handler = Arc::new(CancellableHandler { delay_ms: 50 });
    let server = Arc::new(ActionServer::new(config, handler));

    let goal = serde_json::json!({});
    let handle = server.send_goal(goal).await.unwrap();

    // Execute in background
    let server_clone = server.clone();
    let handle_clone = handle.clone();
    let exec_task = tokio::spawn(async move {
        server_clone.execute_goal(&handle_clone).await
    });

    // Wait a bit then cancel
    tokio::time::sleep(Duration::from_millis(100)).await;
    handle.cancel();

    // Wait for completion
    let _ = exec_task.await;

    // Status should be canceling or canceled
    let status = handle.status();
    assert!(
        status == GoalStatus::Canceling || status == GoalStatus::Canceled,
        "Expected Canceling or Canceled, got {:?}",
        status
    );
}

/// Test RejectNew goal policy.
#[tokio::test]
async fn test_action_policy_reject_new() {
    let config = ActionConfig::new("exclusive", "/exclusive", "test/action/Exclusive")
        .with_policy(GoalPolicy::RejectNew);
    let handler = Arc::new(CancellableHandler { delay_ms: 100 });
    let server = Arc::new(ActionServer::new(config, handler));

    // Send first goal
    let goal1 = server.send_goal(serde_json::json!({})).await;
    assert!(goal1.is_ok());

    // Send second goal while first is active - should be rejected
    let goal2 = server.send_goal(serde_json::json!({})).await;
    assert!(goal2.is_err());
}

/// Test Preempt goal policy.
#[tokio::test]
async fn test_action_policy_preempt() {
    let config = ActionConfig::new("preemptable", "/preemptable", "test/action/Preemptable")
        .with_policy(GoalPolicy::Preempt);
    let handler = Arc::new(CancellableHandler { delay_ms: 100 });
    let server = Arc::new(ActionServer::new(config, handler));

    // Send first goal
    let handle1 = server.send_goal(serde_json::json!({})).await.unwrap();

    // Execute first goal in background
    let server_clone = server.clone();
    let handle1_clone = handle1.clone();
    tokio::spawn(async move {
        let _ = server_clone.execute_goal(&handle1_clone).await;
    });

    // Wait a bit for execution to start
    tokio::time::sleep(Duration::from_millis(50)).await;

    // Send second goal - should preempt first
    let _handle2 = server.send_goal(serde_json::json!({})).await.unwrap();

    // First goal should be cancelled
    tokio::time::sleep(Duration::from_millis(100)).await;
    let status1 = handle1.status();
    assert!(
        status1 == GoalStatus::Canceling || status1 == GoalStatus::Canceled,
        "Expected first goal to be cancelled, got {:?}",
        status1
    );
}

/// Test that action server tracks goal count correctly.
#[tokio::test]
async fn test_action_stats() {
    let config = ActionConfig::new("stats_test", "/stats_test", "test/action/Stats");
    let handler = Arc::new(ImmediateSuccessHandler);
    let server = Arc::new(ActionServer::new(config, handler));

    // Send multiple goals
    for _ in 0..5 {
        let handle = server
            .send_goal(serde_json::json!({ "x": 0.0, "y": 0.0 }))
            .await
            .unwrap();
        server.execute_goal(&handle).await.unwrap();
    }

    let stats = server.stats();
    assert_eq!(stats.goals_received, 5);
    assert_eq!(stats.goals_succeeded, 5);
}

/// Test status transitions follow ROS 2 action state machine.
#[tokio::test]
async fn test_action_status_transitions() {
    let config = ActionConfig::new("status_test", "/status_test", "test/action/Status");
    let handler = Arc::new(CancellableHandler { delay_ms: 50 });
    let server = Arc::new(ActionServer::new(config, handler));

    let handle = server.send_goal(serde_json::json!({})).await.unwrap();

    // Initially should be accepted
    let initial_status = handle.status();
    assert_eq!(initial_status, GoalStatus::Accepted);

    // Execute and wait for completion
    let result = server.execute_goal(&handle).await;
    assert!(result.is_ok());

    // Final status should be succeeded
    assert_eq!(handle.status(), GoalStatus::Succeeded);
}

/// Test that unregistered actions return error via manager.
#[tokio::test]
async fn test_action_not_found() {
    let manager = ActionManager::new();

    let result = manager
        .send_goal("/nonexistent", serde_json::json!({}))
        .await;

    assert!(result.is_err());
}

/// Test action config.
#[test]
fn test_action_config() {
    let config = ActionConfig::new("internal", "/my_action", "my_pkg/action/MyAction");
    assert_eq!(config.internal_name, "internal");
    assert_eq!(config.ros_name, "/my_action");
    assert_eq!(config.ros_type, "my_pkg/action/MyAction");
    assert_eq!(config.goal_policy, GoalPolicy::Preempt); // Default
}

/// Test goal ID uniqueness.
#[tokio::test]
async fn test_action_goal_id_unique() {
    let config = ActionConfig::new("id_test", "/id_test", "test/action/IdTest")
        .with_max_concurrent(0); // Unlimited concurrent goals
    let handler = Arc::new(ImmediateSuccessHandler);
    let server = ActionServer::new(config, handler);

    let handle1 = server
        .send_goal(serde_json::json!({ "x": 1.0, "y": 0.0 }))
        .await
        .unwrap();

    let handle2 = server
        .send_goal(serde_json::json!({ "x": 2.0, "y": 0.0 }))
        .await
        .unwrap();

    // Goal IDs should be different
    assert_ne!(handle1.id, handle2.id);
}

/// Test action manager registration and lookup.
#[tokio::test]
async fn test_action_manager() {
    let manager = ActionManager::new();

    manager
        .register(
            ActionConfig::new("navigate", "/navigate", "nav_msgs/action/NavigateToPose"),
            Arc::new(ImmediateSuccessHandler),
        )
        .unwrap();

    assert_eq!(manager.len(), 1);
    assert!(manager.get("/navigate").is_some());

    // Send goal via manager
    let goal = serde_json::json!({ "x": 1.0, "y": 2.0 });
    let handle = manager.send_goal("/navigate", goal).await.unwrap();
    assert!(!handle.id.is_nil());
}

/// Test duplicate action registration fails.
#[test]
fn test_action_duplicate_registration() {
    let manager = ActionManager::new();

    manager
        .register(
            ActionConfig::new("test", "/test", "test/action/Test"),
            Arc::new(ImmediateSuccessHandler),
        )
        .unwrap();

    // Duplicate should fail
    let result = manager.register(
        ActionConfig::new("test2", "/test", "test/action/Test"),
        Arc::new(ImmediateSuccessHandler),
    );
    assert!(result.is_err());
}
