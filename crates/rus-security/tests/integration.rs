//! Integration tests for the rus-security crate.
//!
//! These tests verify the security components work correctly together.

use rus_security::*;
use rus_skills::SafetyLevel;
use std::sync::Arc;
use std::time::Duration;

/// Test that the security context flows through authorization properly.
#[tokio::test]
async fn test_security_context_authorization_flow() {
    // Set up authorization with policy
    let policy = AuthorizationPolicy::new()
        .with_role(
            "operator",
            authorization::RoleDefinition::new("operator")
                .allow_skill("navigate_*")
                .allow_skill("get_*")
                .with_max_safety(SafetyLevel::HighRisk),
        )
        .with_role(
            "viewer",
            authorization::RoleDefinition::new("viewer")
                .allow_skill("get_*")
                .with_max_safety(SafetyLevel::ReadOnly),
        )
        .with_default_role("viewer");

    let auth_manager = AuthorizationManager::with_policy(policy);
    auth_manager.assign_role("robot_operator", "operator");

    // Create security contexts
    let operator_ctx =
        SecurityContext::new(context::Identity::new("robot_operator")).with_auth_method("token");

    let viewer_ctx =
        SecurityContext::new(context::Identity::new("guest")).with_auth_method("token");

    // Operator can navigate
    assert!(
        auth_manager
            .is_authorized(&operator_ctx, "navigate_to", SafetyLevel::LowRisk)
            .await
    );
    assert!(
        auth_manager
            .is_authorized(&operator_ctx, "navigate_home", SafetyLevel::HighRisk)
            .await
    );

    // Operator can get info
    assert!(
        auth_manager
            .is_authorized(&operator_ctx, "get_battery", SafetyLevel::ReadOnly)
            .await
    );

    // Viewer can only get info
    assert!(
        auth_manager
            .is_authorized(&viewer_ctx, "get_battery", SafetyLevel::ReadOnly)
            .await
    );

    // Viewer cannot navigate
    assert!(
        !auth_manager
            .is_authorized(&viewer_ctx, "navigate_to", SafetyLevel::LowRisk)
            .await
    );
}

/// Test dual authorization workflow.
#[tokio::test]
async fn test_dual_authorization_workflow() {
    let policy = AuthorizationPolicy::new()
        .with_role(
            "operator",
            authorization::RoleDefinition::new("operator")
                .allow_skill("*")
                .with_max_safety(SafetyLevel::Critical),
        )
        .with_role(
            "supervisor",
            authorization::RoleDefinition::new("supervisor")
                .allow_skill("*")
                .with_max_safety(SafetyLevel::Critical)
                .with_approve_permission(),
        )
        .with_default_role("operator")
        .require_dual_auth_for_safety(SafetyLevel::Critical);

    let auth_manager = Arc::new(AuthorizationManager::with_policy(policy));
    auth_manager.assign_role("supervisor1", "supervisor");

    let operator_ctx = SecurityContext::new(context::Identity::new("operator1"));

    // Request authorization for critical skill
    let result = auth_manager
        .check(&operator_ctx, "emergency_stop", SafetyLevel::Critical)
        .await;

    match result {
        AuthorizationResult::DualAuthRequired { request_id } => {
            // Supervisor approves in a separate task
            let manager = auth_manager.clone();
            let approve_task = tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(10)).await;
                manager.approve(request_id, "supervisor1")
            });

            // Wait for approval
            let approved = auth_manager
                .wait_for_decision(request_id, Duration::from_secs(1))
                .await;
            assert!(approved.is_ok());
            assert!(approved.unwrap());

            approve_task.await.unwrap().unwrap();
        }
        _ => panic!("Expected DualAuthRequired, got {:?}", result),
    }
}

/// Test secret store with expiration.
#[test]
fn test_secret_lifecycle() {
    let store = SecretStore::new();

    // Store a simple secret
    store.store_value("api_key", "secret123").unwrap();
    assert!(store.contains("api_key"));

    // Retrieve and use secret
    let secret = store.get("api_key").unwrap();
    assert_eq!(secret.expose(), "secret123");

    // Store an expiring secret
    let expiring = Secret::with_metadata(
        "temp_token",
        secrets::SecretMetadata::named("temp").with_expiration(Duration::from_millis(5)),
    );
    store.store("temp", expiring).unwrap();

    // Should exist initially
    assert!(store.contains("temp"));

    // Wait for expiration (use std::thread::sleep since Instant is std::time based)
    std::thread::sleep(Duration::from_millis(20));

    // Should be gone
    assert!(!store.contains("temp"));
}

/// Test secret rotation.
#[tokio::test]
async fn test_secret_rotation() {
    let store = SecretStore::new();

    // Store a rotatable secret
    let secret = Secret::with_metadata(
        "old_value",
        secrets::SecretMetadata::named("rotatable").rotatable(),
    );
    store.store("db_password", secret).unwrap();

    // Rotate the secret
    store.rotate("db_password", "new_value").unwrap();

    // Verify new value
    let rotated = store.get("db_password").unwrap();
    assert_eq!(rotated.expose(), "new_value");
}

/// Test audit log integrity.
#[tokio::test]
async fn test_audit_log_integrity_chain() {
    let log = AuditLog::new();

    // Log multiple events
    for i in 0..10 {
        log.log(AuditEvent::SystemEvent {
            event: format!("event_{}", i),
        })
        .unwrap();
    }

    // Verify integrity
    assert!(log.verify_integrity().is_ok());

    // Get recent entries
    let entries = log.recent(10);
    assert_eq!(entries.len(), 10);

    // Each entry should have a hash linking to previous
    for entry in &entries {
        assert!(entry.hash.is_some());
        assert!(entry.verify_hash());
    }
}

/// Test audit log with security events.
#[tokio::test]
async fn test_security_event_auditing() {
    let audit_log = Arc::new(AuditLog::new());

    // Log authentication events
    audit_log
        .log(AuditEvent::AuthenticationAttempt {
            identity: "user1".to_string(),
            success: true,
        })
        .unwrap();

    audit_log
        .log(AuditEvent::AuthenticationAttempt {
            identity: "attacker".to_string(),
            success: false,
        })
        .unwrap();

    // Log authorization events
    audit_log
        .log(AuditEvent::AuthorizationCheck {
            identity: "user1".to_string(),
            resource: "navigate_to".to_string(),
            allowed: true,
        })
        .unwrap();

    audit_log
        .log(AuditEvent::AuthorizationCheck {
            identity: "user1".to_string(),
            resource: "admin_panel".to_string(),
            allowed: false,
        })
        .unwrap();

    // Filter by severity
    let high_severity = audit_log.by_severity(AuditSeverity::High);
    assert!(!high_severity.is_empty());

    // Total logged
    assert_eq!(audit_log.len(), 4);
}

/// Test SROS2 permissions configuration.
#[test]
fn test_sros2_permissions_workflow() {
    let policy = sros2::Sros2Policy::new(0)
        .with_node(
            sros2::Sros2Permissions::new("robot_controller")
                .allow_publish("/cmd_vel")
                .allow_subscribe("/odom")
                .allow_subscribe("/scan")
                .allow_call_service("/get_map"),
        )
        .with_node(
            sros2::Sros2Permissions::new("teleop_node")
                .allow_publish("/cmd_vel")
                .allow_subscribe("/joy"),
        );

    let config = policy.into_config();

    // Verify permissions
    assert!(config.is_topic_allowed("robot_controller", "/cmd_vel", sros2::TopicAccess::Publish));
    assert!(config.is_topic_allowed("robot_controller", "/odom", sros2::TopicAccess::Subscribe));
    assert!(config.is_service_allowed("robot_controller", "/get_map", sros2::ServiceAccess::Call));

    // teleop_node can publish cmd_vel
    assert!(config.is_topic_allowed("teleop_node", "/cmd_vel", sros2::TopicAccess::Publish));

    // But not subscribe to odom
    assert!(!config.is_topic_allowed("teleop_node", "/odom", sros2::TopicAccess::Subscribe));
}

/// Test keystore operations.
#[test]
fn test_keystore_key_generation_and_signing() {
    let store = KeyStore::new();

    // Generate a key pair
    let entry = store
        .generate_key_pair(KeyType::Identity, Some("test_node"))
        .unwrap();
    store.store("test_key", entry).unwrap();

    // Sign some data
    let data = b"Important message to sign";
    let signature = store.sign("test_key", data).unwrap();

    // Signature should be present
    assert!(!signature.is_empty());
    assert_eq!(signature.len(), 64); // Ed25519 signature size
}

/// Test security context nesting.
#[test]
fn test_security_context_nesting() {
    let root = SecurityContext::new(context::Identity::new("root_user"))
        .with_session("session123")
        .authenticate();

    let child = root.child(context::Identity::node("robot_controller"));

    assert_eq!(child.session_id, Some("session123".to_string()));
    assert!(child.authenticated);
    assert!(child.parent().is_some());
    assert_eq!(child.root().identity_name(), "root_user");

    let nested = child.nested();
    assert_eq!(nested.identity_name(), "robot_controller");
    assert!(nested.parent().is_some());
}

/// Test end-to-end security flow.
#[tokio::test]
async fn test_end_to_end_security_flow() {
    // Set up components
    let audit_log = Arc::new(AuditLog::new());
    let secret_store = SecretStore::new();
    let key_store = KeyStore::new();

    // Configure authorization
    let policy = AuthorizationPolicy::new()
        .with_role(
            "robot",
            authorization::RoleDefinition::new("robot")
                .allow_skill("navigate_*")
                .allow_skill("get_*")
                .with_max_safety(SafetyLevel::HighRisk),
        )
        .with_default_role("robot");

    let auth_manager = AuthorizationManager::with_policy(policy).with_audit_log(audit_log.clone());

    // Store credentials
    secret_store
        .store_value("ros_password", "secure_password")
        .unwrap();

    // Generate identity key
    let identity_key = key_store
        .generate_key_pair(KeyType::Identity, Some("robot"))
        .unwrap();
    key_store.store("robot_identity", identity_key).unwrap();

    // Create authenticated context
    let ctx = SecurityContext::new(context::Identity::node("robot"))
        .with_auth_method("certificate")
        .with_session("session_001");

    // Check authorization (should log to audit)
    let allowed = auth_manager
        .is_authorized(&ctx, "navigate_to", SafetyLevel::HighRisk)
        .await;
    assert!(allowed);

    let denied = auth_manager
        .is_authorized(&ctx, "admin_command", SafetyLevel::Critical)
        .await;
    assert!(!denied); // Exceeds max safety level

    // Verify audit trail
    let entries = audit_log.recent(10);
    assert!(entries.len() >= 2);
}
