//! QoS compatibility tests.
//!
//! Verifies Quality of Service settings are respected.
//! Reference: https://docs.ros.org/en/humble/Concepts/About-Quality-of-Service-Settings.html

use rus_ros2::qos::{
    Durability, History, Liveliness, QosPreset, QosProfile, Reliability,
};
use std::time::Duration;

/// Test default QoS profile.
#[test]
fn test_qos_default() {
    let qos = QosProfile::default();

    assert_eq!(qos.reliability, Reliability::Reliable);
    assert_eq!(qos.durability, Durability::Volatile);
    assert_eq!(qos.depth, 10);
}

/// Test sensor data QoS preset.
#[test]
fn test_qos_sensor_data() {
    let qos = QosProfile::sensor_data();

    assert_eq!(qos.reliability, Reliability::BestEffort);
    assert_eq!(qos.durability, Durability::Volatile);
    assert_eq!(qos.depth, 5);
}

/// Test parameters QoS preset.
#[test]
fn test_qos_parameters() {
    let qos = QosProfile::parameters();

    assert_eq!(qos.reliability, Reliability::Reliable);
    assert_eq!(qos.durability, Durability::TransientLocal);
}

/// Test services QoS preset.
#[test]
fn test_qos_services() {
    let qos = QosProfile::services();

    assert_eq!(qos.reliability, Reliability::Reliable);
    assert_eq!(qos.durability, Durability::Volatile);
}

/// Test QoS builder pattern.
#[test]
fn test_qos_builder() {
    let qos = QosProfile::default()
        .reliability(Reliability::BestEffort)
        .durability(Durability::TransientLocal)
        .depth(100)
        .deadline(Duration::from_millis(100))
        .lifespan(Duration::from_secs(10))
        .liveliness(Liveliness::ManualByTopic)
        .liveliness_lease(Duration::from_secs(5));

    assert_eq!(qos.reliability, Reliability::BestEffort);
    assert_eq!(qos.durability, Durability::TransientLocal);
    assert_eq!(qos.depth, 100);
    assert_eq!(qos.deadline, Some(Duration::from_millis(100)));
    assert_eq!(qos.lifespan, Some(Duration::from_secs(10)));
    assert_eq!(qos.liveliness, Liveliness::ManualByTopic);
    assert_eq!(qos.liveliness_lease, Some(Duration::from_secs(5)));
}

/// Test from_preset.
#[test]
fn test_qos_from_preset() {
    let default_qos = QosProfile::from_preset(QosPreset::Default);
    assert_eq!(default_qos.reliability, Reliability::Reliable);

    let sensor_qos = QosProfile::from_preset(QosPreset::SensorData);
    assert_eq!(sensor_qos.reliability, Reliability::BestEffort);

    let param_qos = QosProfile::from_preset(QosPreset::Parameters);
    assert_eq!(param_qos.durability, Durability::TransientLocal);

    let service_qos = QosProfile::from_preset(QosPreset::Services);
    assert_eq!(service_qos.reliability, Reliability::Reliable);
}

/// Test reliable QoS.
#[test]
fn test_qos_reliable() {
    let qos = QosProfile::default().reliability(Reliability::Reliable);

    // Reliable should guarantee delivery
    assert_eq!(qos.reliability, Reliability::Reliable);
}

/// Test best effort QoS.
#[test]
fn test_qos_best_effort() {
    let qos = QosProfile::default().reliability(Reliability::BestEffort);

    // Best effort does not guarantee delivery
    assert_eq!(qos.reliability, Reliability::BestEffort);
}

/// Test volatile durability.
#[test]
fn test_qos_volatile() {
    let qos = QosProfile::default().durability(Durability::Volatile);

    // Volatile: no persistence
    assert_eq!(qos.durability, Durability::Volatile);
}

/// Test transient local durability.
#[test]
fn test_qos_transient_local() {
    let qos = QosProfile::default().durability(Durability::TransientLocal);

    // TransientLocal: late subscribers get last published value
    assert_eq!(qos.durability, Durability::TransientLocal);
}

/// Test history depth.
#[test]
fn test_qos_history_depth() {
    let qos = QosProfile::default()
        .history(History::KeepLast)
        .depth(50);

    assert_eq!(qos.history, History::KeepLast);
    assert_eq!(qos.depth, 50);
}

/// Test keep all history.
#[test]
fn test_qos_keep_all() {
    let qos = QosProfile::default().history(History::KeepAll);

    assert_eq!(qos.history, History::KeepAll);
    // Depth is ignored for KeepAll
}

/// Test deadline QoS.
#[test]
fn test_qos_deadline() {
    let deadline = Duration::from_millis(100);
    let qos = QosProfile::default().deadline(deadline);

    assert_eq!(qos.deadline, Some(deadline));
}

/// Test lifespan QoS.
#[test]
fn test_qos_lifespan() {
    let lifespan = Duration::from_secs(60);
    let qos = QosProfile::default().lifespan(lifespan);

    assert_eq!(qos.lifespan, Some(lifespan));
}

/// Test liveliness QoS.
#[test]
fn test_qos_liveliness() {
    let qos = QosProfile::default()
        .liveliness(Liveliness::ManualByNode)
        .liveliness_lease(Duration::from_secs(1));

    assert_eq!(qos.liveliness, Liveliness::ManualByNode);
    assert_eq!(qos.liveliness_lease, Some(Duration::from_secs(1)));
}

/// Test automatic liveliness.
#[test]
fn test_qos_liveliness_automatic() {
    let qos = QosProfile::default().liveliness(Liveliness::Automatic);

    assert_eq!(qos.liveliness, Liveliness::Automatic);
}

/// Test QoS compatibility check - reliable to reliable.
#[test]
fn test_qos_compatibility_reliable_reliable() {
    let pub_qos = QosProfile::default().reliability(Reliability::Reliable);
    let sub_qos = QosProfile::default().reliability(Reliability::Reliable);

    // Reliable pub with reliable sub is compatible
    assert!(pub_qos.is_compatible_with(&sub_qos));
}

/// Test QoS compatibility check - best effort to best effort.
#[test]
fn test_qos_compatibility_best_effort_best_effort() {
    let pub_qos = QosProfile::default().reliability(Reliability::BestEffort);
    let sub_qos = QosProfile::default().reliability(Reliability::BestEffort);

    // Best effort pub with best effort sub is compatible
    assert!(pub_qos.is_compatible_with(&sub_qos));
}

/// Test QoS compatibility check - reliable to best effort.
#[test]
fn test_qos_compatibility_reliable_best_effort() {
    let pub_qos = QosProfile::default().reliability(Reliability::Reliable);
    let sub_qos = QosProfile::default().reliability(Reliability::BestEffort);

    // Reliable pub can serve best effort sub
    assert!(pub_qos.is_compatible_with(&sub_qos));
}

/// Test QoS compatibility check - best effort to reliable (incompatible).
#[test]
fn test_qos_compatibility_best_effort_reliable() {
    let pub_qos = QosProfile::default().reliability(Reliability::BestEffort);
    let sub_qos = QosProfile::default().reliability(Reliability::Reliable);

    // Best effort pub cannot serve reliable sub
    assert!(!pub_qos.is_compatible_with(&sub_qos));
}

/// Test QoS compatibility check - durability.
#[test]
fn test_qos_compatibility_durability() {
    let transient_pub = QosProfile::default().durability(Durability::TransientLocal);
    let volatile_sub = QosProfile::default().durability(Durability::Volatile);

    // TransientLocal pub can serve volatile sub
    assert!(transient_pub.is_compatible_with(&volatile_sub));

    let volatile_pub = QosProfile::default().durability(Durability::Volatile);
    let transient_sub = QosProfile::default().durability(Durability::TransientLocal);

    // Volatile pub cannot serve transient local sub
    assert!(!volatile_pub.is_compatible_with(&transient_sub));
}

/// Test QoS profile cloning.
#[test]
fn test_qos_clone() {
    let original = QosProfile::default()
        .reliability(Reliability::BestEffort)
        .depth(42);

    let cloned = original.clone();

    assert_eq!(cloned.reliability, Reliability::BestEffort);
    assert_eq!(cloned.depth, 42);
}

/// Test QoS profile debug output.
#[test]
fn test_qos_debug() {
    let qos = QosProfile::sensor_data();
    let debug_str = format!("{:?}", qos);

    assert!(debug_str.contains("BestEffort"));
}
