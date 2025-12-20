//! TF2 compatibility tests.
//!
//! Verifies transform broadcasting and lookup functionality.
//! Reference: http://wiki.ros.org/tf2

use rus_ros2::tf2::{
    BufferConfig, Quaternion, StaticTransformBroadcaster, Transform, TransformBroadcaster,
    TransformBuffer, TransformListener, TransformStamped, Vector3,
};
use rus_ros2::types::Timestamp;
use std::sync::Arc;
use std::time::Duration;

/// Test transform broadcast and lookup.
#[test]
fn test_tf_broadcast_lookup() {
    let buffer = Arc::new(TransformBuffer::default());
    let broadcaster = TransformBroadcaster::new(buffer.clone());
    let listener = TransformListener::new(buffer.clone());

    // Broadcast a transform
    broadcaster.send_transform(TransformStamped::new(
        "map",
        "odom",
        Transform::from_xy_yaw(1.0, 2.0, 0.5),
    ));

    // Lookup should succeed
    let tf = listener.lookup_transform("map", "odom", None).unwrap();
    assert_eq!(tf.header.frame_id, "map");
    assert_eq!(tf.child_frame_id, "odom");
    assert!((tf.transform.translation.x - 1.0).abs() < 0.001);
    assert!((tf.transform.translation.y - 2.0).abs() < 0.001);
}

/// Test static transform broadcast.
#[test]
fn test_tf_static() {
    let buffer = Arc::new(TransformBuffer::default());
    let static_broadcaster = StaticTransformBroadcaster::new(buffer.clone());
    let listener = TransformListener::new(buffer.clone());

    // Broadcast static transform
    static_broadcaster.send_transform(TransformStamped::new(
        "base_link",
        "laser",
        Transform::new(
            Vector3::new(0.1, 0.0, 0.2),
            Quaternion::identity(),
        ),
    ));

    // Should be able to look up
    assert!(listener.can_transform("base_link", "laser"));

    let tf = listener.lookup_transform("base_link", "laser", None).unwrap();
    assert!((tf.transform.translation.x - 0.1).abs() < 0.001);
    assert!((tf.transform.translation.z - 0.2).abs() < 0.001);
}

/// Test transform tree structure.
#[test]
fn test_tf_tree() {
    let buffer = Arc::new(TransformBuffer::default());
    let static_broadcaster = StaticTransformBroadcaster::new(buffer.clone());
    let listener = TransformListener::new(buffer);

    // Create a simple tree: map -> odom -> base_link -> laser
    static_broadcaster.send_transform(TransformStamped::new(
        "map",
        "odom",
        Transform::identity(),
    ));
    static_broadcaster.send_transform(TransformStamped::new(
        "odom",
        "base_link",
        Transform::identity(),
    ));
    static_broadcaster.send_transform(TransformStamped::new(
        "base_link",
        "laser",
        Transform::identity(),
    ));

    // All frames should be visible
    let frames = listener.all_frames();
    assert!(frames.contains(&"map".to_string()));
    assert!(frames.contains(&"odom".to_string()));
    assert!(frames.contains(&"base_link".to_string()));
    assert!(frames.contains(&"laser".to_string()));
}

/// Test can_transform check.
#[test]
fn test_tf_can_transform() {
    let buffer = Arc::new(TransformBuffer::default());
    let broadcaster = TransformBroadcaster::new(buffer.clone());
    let listener = TransformListener::new(buffer.clone());

    // Initially no transforms
    assert!(!listener.can_transform("a", "b"));

    // Add transform
    broadcaster.send_transform(TransformStamped::new(
        "a",
        "b",
        Transform::identity(),
    ));

    // Now should be available
    assert!(listener.can_transform("a", "b"));

    // Reverse direction not available (not a full TF tree implementation)
    assert!(!listener.can_transform("b", "a"));
}

/// Test transform with timestamp lookup.
#[test]
fn test_tf_timing() {
    let buffer = Arc::new(TransformBuffer::default());
    let broadcaster = TransformBroadcaster::new(buffer.clone());
    let listener = TransformListener::new(buffer.clone());

    // Broadcast transforms at different times
    let stamp1 = Timestamp { sec: 100, nanosec: 0 };
    let stamp2 = Timestamp { sec: 101, nanosec: 0 };
    let stamp3 = Timestamp { sec: 102, nanosec: 0 };

    broadcaster.send_transform(TransformStamped::with_time(
        "odom",
        "base",
        Transform::from_xy_yaw(1.0, 0.0, 0.0),
        stamp1,
    ));

    broadcaster.send_transform(TransformStamped::with_time(
        "odom",
        "base",
        Transform::from_xy_yaw(2.0, 0.0, 0.0),
        stamp2,
    ));

    broadcaster.send_transform(TransformStamped::with_time(
        "odom",
        "base",
        Transform::from_xy_yaw(3.0, 0.0, 0.0),
        stamp3,
    ));

    // Lookup latest (no time specified)
    let latest = listener.lookup_transform("odom", "base", None).unwrap();
    assert!((latest.transform.translation.x - 3.0).abs() < 0.001);

    // Lookup at specific time (should get closest)
    let at_time = listener
        .lookup_transform("odom", "base", Some(stamp2))
        .unwrap();
    assert!((at_time.transform.translation.x - 2.0).abs() < 0.001);
}

/// Test transform buffer capacity.
#[test]
fn test_tf_buffer_capacity() {
    let config = BufferConfig {
        cache_duration: Duration::from_secs(10),
        max_entries: 5,
    };
    let buffer = Arc::new(TransformBuffer::new(config));
    let broadcaster = TransformBroadcaster::new(buffer.clone());
    let listener = TransformListener::new(buffer.clone());

    // Add more transforms than capacity
    for i in 0..10 {
        broadcaster.send_transform(TransformStamped::with_time(
            "odom",
            "base",
            Transform::from_xy_yaw(i as f64, 0.0, 0.0),
            Timestamp { sec: i as i32, nanosec: 0 },
        ));
    }

    // Should still be able to lookup
    let tf = listener.lookup_transform("odom", "base", None).unwrap();
    // Latest transform should be x=9
    assert!((tf.transform.translation.x - 9.0).abs() < 0.001);
}

/// Test transform buffer clear.
#[test]
fn test_tf_buffer_clear() {
    let buffer = Arc::new(TransformBuffer::default());
    let broadcaster = TransformBroadcaster::new(buffer.clone());
    let listener = TransformListener::new(buffer.clone());

    broadcaster.send_transform(TransformStamped::new(
        "a",
        "b",
        Transform::identity(),
    ));

    assert!(listener.can_transform("a", "b"));

    buffer.clear();

    assert!(!listener.can_transform("a", "b"));
}

/// Test Vector3 operations.
#[test]
fn test_vector3() {
    let v1 = Vector3::new(1.0, 2.0, 3.0);
    assert_eq!(v1.x, 1.0);
    assert_eq!(v1.y, 2.0);
    assert_eq!(v1.z, 3.0);

    let v2 = Vector3::zero();
    assert_eq!(v2.x, 0.0);
    assert_eq!(v2.y, 0.0);
    assert_eq!(v2.z, 0.0);
}

/// Test Quaternion operations.
#[test]
fn test_quaternion() {
    let q_identity = Quaternion::identity();
    assert_eq!(q_identity.w, 1.0);
    assert_eq!(q_identity.x, 0.0);
    assert_eq!(q_identity.y, 0.0);
    assert_eq!(q_identity.z, 0.0);

    // Zero rotation should give identity
    let q_zero = Quaternion::from_rpy(0.0, 0.0, 0.0);
    assert!((q_zero.w - 1.0).abs() < 0.001);

    // 90 degree yaw rotation
    let q_yaw = Quaternion::from_rpy(0.0, 0.0, std::f64::consts::FRAC_PI_2);
    // w and z should be approximately sqrt(2)/2
    let expected = (std::f64::consts::FRAC_PI_4).cos();
    assert!((q_yaw.w - expected).abs() < 0.001);
}

/// Test Quaternion normalization.
#[test]
fn test_quaternion_normalize() {
    let q = Quaternion::new(1.0, 1.0, 1.0, 1.0);
    let q_norm = q.normalize();

    // Normalized quaternion should have magnitude 1
    let mag = (q_norm.x.powi(2) + q_norm.y.powi(2) + q_norm.z.powi(2) + q_norm.w.powi(2)).sqrt();
    assert!((mag - 1.0).abs() < 0.001);
}

/// Test Transform construction.
#[test]
fn test_transform() {
    let tf = Transform::new(
        Vector3::new(1.0, 2.0, 3.0),
        Quaternion::identity(),
    );

    assert_eq!(tf.translation.x, 1.0);
    assert_eq!(tf.translation.y, 2.0);
    assert_eq!(tf.translation.z, 3.0);
    assert_eq!(tf.rotation.w, 1.0);

    let tf_identity = Transform::identity();
    assert_eq!(tf_identity.translation.x, 0.0);
    assert_eq!(tf_identity.rotation.w, 1.0);
}

/// Test Transform from x, y, yaw.
#[test]
fn test_transform_from_xy_yaw() {
    let tf = Transform::from_xy_yaw(5.0, 3.0, 1.57);

    assert!((tf.translation.x - 5.0).abs() < 0.001);
    assert!((tf.translation.y - 3.0).abs() < 0.001);
    assert_eq!(tf.translation.z, 0.0); // z should be 0 for 2D transform
}

/// Test TransformStamped construction.
#[test]
fn test_transform_stamped() {
    let ts = TransformStamped::new(
        "parent_frame",
        "child_frame",
        Transform::from_xy_yaw(1.0, 2.0, 0.0),
    );

    assert_eq!(ts.header.frame_id, "parent_frame");
    assert_eq!(ts.child_frame_id, "child_frame");
    assert!((ts.transform.translation.x - 1.0).abs() < 0.001);
}

/// Test broadcast multiple transforms.
#[test]
fn test_tf_broadcast_multiple() {
    let buffer = Arc::new(TransformBuffer::default());
    let broadcaster = TransformBroadcaster::new(buffer.clone());
    let listener = TransformListener::new(buffer.clone());

    let transforms = vec![
        TransformStamped::new("map", "odom", Transform::identity()),
        TransformStamped::new("odom", "base_link", Transform::identity()),
        TransformStamped::new("base_link", "laser", Transform::identity()),
    ];

    broadcaster.send_transforms(transforms);

    assert!(listener.can_transform("map", "odom"));
    assert!(listener.can_transform("odom", "base_link"));
    assert!(listener.can_transform("base_link", "laser"));
}

/// Test lookup nonexistent transform.
#[test]
fn test_tf_lookup_not_found() {
    let buffer = Arc::new(TransformBuffer::default());
    let listener = TransformListener::new(buffer);

    let result = listener.lookup_transform("foo", "bar", None);
    assert!(result.is_err());
}

/// Test all_frames returns correct frames.
#[test]
fn test_tf_all_frames() {
    let buffer = TransformBuffer::default();

    buffer.set_transform(
        TransformStamped::new("map", "odom", Transform::identity()),
        true,
    );
    buffer.set_transform(
        TransformStamped::new("odom", "base_link", Transform::identity()),
        false,
    );

    let frames = buffer.all_frames();
    assert!(frames.len() >= 3);
    assert!(frames.contains(&"map".to_string()));
    assert!(frames.contains(&"odom".to_string()));
    assert!(frames.contains(&"base_link".to_string()));
}
