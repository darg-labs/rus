//! Lifecycle compatibility tests.
//!
//! Verifies that lifecycle node behavior matches ROS 2 specification.
//! Reference: https://design.ros2.org/articles/node_lifecycle.html

use crate::fixtures::BridgeFixture;
use rus_ros2::{LifecycleNode, LifecycleState, LifecycleTransition};

/// Test that lifecycle node starts in unconfigured state.
#[test]
fn test_lifecycle_initial_state() {
    let node = LifecycleNode::new("test_node");
    assert_eq!(node.state(), LifecycleState::Unconfigured);
}

/// Test that all standard lifecycle states are reachable.
#[tokio::test]
async fn test_lifecycle_states_reachable() {
    let node = LifecycleNode::new("test_node");

    // Unconfigured -> Inactive (via configure)
    node.configure().await.expect("Configure failed");
    assert_eq!(node.state(), LifecycleState::Inactive);

    // Inactive -> Active (via activate)
    node.activate().await.expect("Activate failed");
    assert_eq!(node.state(), LifecycleState::Active);

    // Active -> Inactive (via deactivate)
    node.deactivate().await.expect("Deactivate failed");
    assert_eq!(node.state(), LifecycleState::Inactive);

    // Inactive -> Unconfigured (via cleanup)
    node.cleanup().await.expect("Cleanup failed");
    assert_eq!(node.state(), LifecycleState::Unconfigured);
}

/// Test configure transition from unconfigured state.
#[tokio::test]
async fn test_configure_transition() {
    let node = LifecycleNode::new("test_node");

    // Should be unconfigured initially
    assert_eq!(node.state(), LifecycleState::Unconfigured);

    // Configure should succeed
    let result = node.configure().await;
    assert!(result.is_ok());
    assert_eq!(node.state(), LifecycleState::Inactive);
}

/// Test that configure from wrong state fails.
#[tokio::test]
async fn test_configure_from_active_fails() {
    let node = LifecycleNode::new("test_node");

    // Go to active state
    node.configure().await.unwrap();
    node.activate().await.unwrap();
    assert_eq!(node.state(), LifecycleState::Active);

    // Configure from active should fail
    let result = node.configure().await;
    assert!(result.is_err());
    // State should remain active
    assert_eq!(node.state(), LifecycleState::Active);
}

/// Test activate transition from inactive state.
#[tokio::test]
async fn test_activate_transition() {
    let node = LifecycleNode::new("test_node");

    // Configure first
    node.configure().await.unwrap();
    assert_eq!(node.state(), LifecycleState::Inactive);

    // Activate should succeed
    let result = node.activate().await;
    assert!(result.is_ok());
    assert_eq!(node.state(), LifecycleState::Active);
}

/// Test that activate from unconfigured state fails.
#[tokio::test]
async fn test_activate_from_unconfigured_fails() {
    let node = LifecycleNode::new("test_node");

    // Try to activate without configuring
    let result = node.activate().await;
    assert!(result.is_err());
    assert_eq!(node.state(), LifecycleState::Unconfigured);
}

/// Test deactivate transition from active state.
#[tokio::test]
async fn test_deactivate_transition() {
    let node = LifecycleNode::new("test_node");

    // Go to active
    node.configure().await.unwrap();
    node.activate().await.unwrap();
    assert_eq!(node.state(), LifecycleState::Active);

    // Deactivate should succeed
    let result = node.deactivate().await;
    assert!(result.is_ok());
    assert_eq!(node.state(), LifecycleState::Inactive);
}

/// Test cleanup transition from inactive state.
#[tokio::test]
async fn test_cleanup_transition() {
    let node = LifecycleNode::new("test_node");

    // Configure to get to inactive
    node.configure().await.unwrap();
    assert_eq!(node.state(), LifecycleState::Inactive);

    // Cleanup should succeed and return to unconfigured
    let result = node.cleanup().await;
    assert!(result.is_ok());
    assert_eq!(node.state(), LifecycleState::Unconfigured);
}

/// Test shutdown transition.
#[tokio::test]
async fn test_shutdown_transition() {
    let node = LifecycleNode::new("test_node");

    // Configure and activate
    node.configure().await.unwrap();
    node.activate().await.unwrap();

    // Shutdown from active
    let result = node.shutdown().await;
    assert!(result.is_ok());
    assert_eq!(node.state(), LifecycleState::Finalized);
}

/// Test that shutdown can be called from any primary state.
#[tokio::test]
async fn test_shutdown_from_any_state() {
    // From unconfigured
    let node1 = LifecycleNode::new("test_node_1");
    assert!(node1.shutdown().await.is_ok());
    assert_eq!(node1.state(), LifecycleState::Finalized);

    // From inactive
    let node2 = LifecycleNode::new("test_node_2");
    node2.configure().await.unwrap();
    assert!(node2.shutdown().await.is_ok());
    assert_eq!(node2.state(), LifecycleState::Finalized);

    // From active
    let node3 = LifecycleNode::new("test_node_3");
    node3.configure().await.unwrap();
    node3.activate().await.unwrap();
    assert!(node3.shutdown().await.is_ok());
    assert_eq!(node3.state(), LifecycleState::Finalized);
}

/// Test available transitions from each state.
#[test]
fn test_available_transitions() {
    let node = LifecycleNode::new("test_node");

    // From unconfigured
    let transitions = node.get_available_transitions();
    assert!(transitions.contains(&LifecycleTransition::Configure));
    assert!(transitions.contains(&LifecycleTransition::UnconfiguredShutdown));
    assert!(!transitions.contains(&LifecycleTransition::Activate));
}

/// Test that transition to finalized state is terminal.
#[tokio::test]
async fn test_finalized_is_terminal() {
    let node = LifecycleNode::new("test_node");

    // Shutdown to finalized
    node.shutdown().await.unwrap();
    assert_eq!(node.state(), LifecycleState::Finalized);

    // No transitions should be available from finalized
    let transitions = node.get_available_transitions();
    assert!(transitions.is_empty());

    // All transitions should fail
    assert!(node.configure().await.is_err());
    assert!(node.activate().await.is_err());
    assert!(node.deactivate().await.is_err());
    assert!(node.cleanup().await.is_err());
}

/// Test state display strings match ROS 2 convention.
#[test]
fn test_lifecycle_state_display() {
    assert_eq!(LifecycleState::Unconfigured.to_string(), "unconfigured");
    assert_eq!(LifecycleState::Inactive.to_string(), "inactive");
    assert_eq!(LifecycleState::Active.to_string(), "active");
    assert_eq!(LifecycleState::Finalized.to_string(), "finalized");
}

/// Test bridge lifecycle integration.
#[tokio::test]
async fn test_bridge_lifecycle() {
    let fixture = BridgeFixture::new("test_robot");

    // Configure the bridge
    fixture.bridge.configure().await.unwrap();
    assert_eq!(fixture.bridge.lifecycle().state(), LifecycleState::Inactive);

    // Activate the bridge
    fixture.bridge.activate().await.unwrap();
    assert_eq!(fixture.bridge.lifecycle().state(), LifecycleState::Active);

    // Deactivate the bridge
    fixture.bridge.deactivate().await.unwrap();
    assert_eq!(fixture.bridge.lifecycle().state(), LifecycleState::Inactive);
}

/// Test rapid state transitions.
#[tokio::test]
async fn test_rapid_transitions() {
    let node = LifecycleNode::new("test_node");

    // Rapidly transition through states multiple times
    for _ in 0..5 {
        node.configure().await.unwrap();
        assert_eq!(node.state(), LifecycleState::Inactive);

        node.activate().await.unwrap();
        assert_eq!(node.state(), LifecycleState::Active);

        node.deactivate().await.unwrap();
        assert_eq!(node.state(), LifecycleState::Inactive);

        node.cleanup().await.unwrap();
        assert_eq!(node.state(), LifecycleState::Unconfigured);
    }
}
