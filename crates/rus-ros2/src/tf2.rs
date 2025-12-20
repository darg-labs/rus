//! TF2 (Transform) integration for ROS 2 compatibility.
//!
//! Provides transform broadcasting and lookup functionality.

use crate::types::{Header, Timestamp};
use crate::{Ros2Error, Ros2Result};
use dashmap::DashMap;
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;
use tracing::{debug, warn};

/// 3D vector.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Vector3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Vector3 {
    /// Create a new vector.
    pub fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    /// Zero vector.
    pub fn zero() -> Self {
        Self::default()
    }
}

/// Quaternion for rotation.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Quaternion {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub w: f64,
}

impl Default for Quaternion {
    fn default() -> Self {
        Self::identity()
    }
}

impl Quaternion {
    /// Create a new quaternion.
    pub fn new(x: f64, y: f64, z: f64, w: f64) -> Self {
        Self { x, y, z, w }
    }

    /// Identity quaternion (no rotation).
    pub fn identity() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            w: 1.0,
        }
    }

    /// Create from roll, pitch, yaw (in radians).
    pub fn from_rpy(roll: f64, pitch: f64, yaw: f64) -> Self {
        let cy = (yaw * 0.5).cos();
        let sy = (yaw * 0.5).sin();
        let cp = (pitch * 0.5).cos();
        let sp = (pitch * 0.5).sin();
        let cr = (roll * 0.5).cos();
        let sr = (roll * 0.5).sin();

        Self {
            x: sr * cp * cy - cr * sp * sy,
            y: cr * sp * cy + sr * cp * sy,
            z: cr * cp * sy - sr * sp * cy,
            w: cr * cp * cy + sr * sp * sy,
        }
    }

    /// Normalize the quaternion.
    pub fn normalize(&self) -> Self {
        let norm = (self.x * self.x + self.y * self.y + self.z * self.z + self.w * self.w).sqrt();
        if norm > 0.0 {
            Self {
                x: self.x / norm,
                y: self.y / norm,
                z: self.z / norm,
                w: self.w / norm,
            }
        } else {
            Self::identity()
        }
    }
}

/// A transform (translation + rotation).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Transform {
    /// Translation component.
    pub translation: Vector3,
    /// Rotation component (quaternion).
    pub rotation: Quaternion,
}

impl Transform {
    /// Create a new transform.
    pub fn new(translation: Vector3, rotation: Quaternion) -> Self {
        Self {
            translation,
            rotation,
        }
    }

    /// Identity transform (no change).
    pub fn identity() -> Self {
        Self {
            translation: Vector3::zero(),
            rotation: Quaternion::identity(),
        }
    }

    /// Create from position and yaw.
    pub fn from_xy_yaw(x: f64, y: f64, yaw: f64) -> Self {
        Self {
            translation: Vector3::new(x, y, 0.0),
            rotation: Quaternion::from_rpy(0.0, 0.0, yaw),
        }
    }
}

/// A stamped transform with frame information.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransformStamped {
    /// Header with timestamp and frame_id (parent frame).
    pub header: Header,
    /// Child frame ID.
    pub child_frame_id: String,
    /// The transform from parent to child.
    pub transform: Transform,
}

impl TransformStamped {
    /// Create a new stamped transform.
    pub fn new(
        parent_frame: impl Into<String>,
        child_frame: impl Into<String>,
        transform: Transform,
    ) -> Self {
        Self {
            header: Header::now(parent_frame),
            child_frame_id: child_frame.into(),
            transform,
        }
    }

    /// Create with a specific timestamp.
    pub fn with_time(
        parent_frame: impl Into<String>,
        child_frame: impl Into<String>,
        transform: Transform,
        stamp: Timestamp,
    ) -> Self {
        Self {
            header: Header {
                stamp,
                frame_id: parent_frame.into(),
            },
            child_frame_id: child_frame.into(),
            transform,
        }
    }
}

/// Transform buffer configuration.
#[derive(Debug, Clone)]
pub struct BufferConfig {
    /// Maximum age of transforms to keep.
    pub cache_duration: Duration,
    /// Maximum number of transforms per frame pair.
    pub max_entries: usize,
}

impl Default for BufferConfig {
    fn default() -> Self {
        Self {
            cache_duration: Duration::from_secs(10),
            max_entries: 100,
        }
    }
}

/// A frame pair key for the transform cache.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct FramePair {
    parent: String,
    child: String,
}

/// Transform buffer storing transforms between frames.
pub struct TransformBuffer {
    config: BufferConfig,
    transforms: DashMap<FramePair, VecDeque<TransformStamped>>,
    static_transforms: DashMap<FramePair, TransformStamped>,
}

impl TransformBuffer {
    /// Create a new transform buffer.
    pub fn new(config: BufferConfig) -> Self {
        Self {
            config,
            transforms: DashMap::new(),
            static_transforms: DashMap::new(),
        }
    }

    /// Add a transform to the buffer.
    pub fn set_transform(&self, tf: TransformStamped, is_static: bool) {
        let key = FramePair {
            parent: tf.header.frame_id.clone(),
            child: tf.child_frame_id.clone(),
        };

        if is_static {
            self.static_transforms.insert(key, tf);
        } else {
            let mut entry = self.transforms.entry(key).or_insert_with(VecDeque::new);

            // Add transform
            entry.push_back(tf);

            // Trim to max entries
            while entry.len() > self.config.max_entries {
                entry.pop_front();
            }
        }
    }

    /// Look up a transform between two frames.
    pub fn lookup_transform(
        &self,
        target_frame: &str,
        source_frame: &str,
        time: Option<Timestamp>,
    ) -> Ros2Result<TransformStamped> {
        // First check static transforms
        let key = FramePair {
            parent: target_frame.to_string(),
            child: source_frame.to_string(),
        };

        if let Some(tf) = self.static_transforms.get(&key) {
            return Ok(tf.clone());
        }

        // Check dynamic transforms
        if let Some(transforms) = self.transforms.get(&key) {
            if transforms.is_empty() {
                return Err(Ros2Error::ParameterError(format!(
                    "No transforms available from {} to {}",
                    source_frame, target_frame
                )));
            }

            // If no specific time, return latest
            if time.is_none() {
                return Ok(transforms.back().unwrap().clone());
            }

            // Find closest transform to requested time
            let target_time = time.unwrap();
            let target_secs = target_time.sec as f64 + target_time.nanosec as f64 * 1e-9;

            let mut best_tf = None;
            let mut best_diff = f64::MAX;

            for tf in transforms.iter() {
                let tf_secs = tf.header.stamp.sec as f64 + tf.header.stamp.nanosec as f64 * 1e-9;
                let diff = (tf_secs - target_secs).abs();
                if diff < best_diff {
                    best_diff = diff;
                    best_tf = Some(tf.clone());
                }
            }

            if let Some(tf) = best_tf {
                return Ok(tf);
            }
        }

        Err(Ros2Error::ParameterError(format!(
            "Transform not found from {} to {}",
            source_frame, target_frame
        )))
    }

    /// Check if a transform is available.
    pub fn can_transform(&self, target_frame: &str, source_frame: &str) -> bool {
        let key = FramePair {
            parent: target_frame.to_string(),
            child: source_frame.to_string(),
        };

        self.static_transforms.contains_key(&key) || self.transforms.contains_key(&key)
    }

    /// Get all known frames.
    pub fn all_frames(&self) -> Vec<String> {
        let mut frames = std::collections::HashSet::new();

        for entry in self.transforms.iter() {
            frames.insert(entry.key().parent.clone());
            frames.insert(entry.key().child.clone());
        }

        for entry in self.static_transforms.iter() {
            frames.insert(entry.key().parent.clone());
            frames.insert(entry.key().child.clone());
        }

        frames.into_iter().collect()
    }

    /// Clear all transforms.
    pub fn clear(&self) {
        self.transforms.clear();
        self.static_transforms.clear();
    }
}

impl Default for TransformBuffer {
    fn default() -> Self {
        Self::new(BufferConfig::default())
    }
}

impl std::fmt::Debug for TransformBuffer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TransformBuffer")
            .field("dynamic_transforms", &self.transforms.len())
            .field("static_transforms", &self.static_transforms.len())
            .finish()
    }
}

/// Transform broadcaster for publishing transforms.
pub struct TransformBroadcaster {
    buffer: Arc<TransformBuffer>,
}

impl TransformBroadcaster {
    /// Create a new transform broadcaster.
    pub fn new(buffer: Arc<TransformBuffer>) -> Self {
        Self { buffer }
    }

    /// Broadcast a transform.
    pub fn send_transform(&self, transform: TransformStamped) {
        debug!(
            parent = %transform.header.frame_id,
            child = %transform.child_frame_id,
            "Broadcasting transform"
        );
        self.buffer.set_transform(transform, false);
    }

    /// Broadcast multiple transforms.
    pub fn send_transforms(&self, transforms: Vec<TransformStamped>) {
        for tf in transforms {
            self.send_transform(tf);
        }
    }
}

/// Static transform broadcaster.
pub struct StaticTransformBroadcaster {
    buffer: Arc<TransformBuffer>,
}

impl StaticTransformBroadcaster {
    /// Create a new static transform broadcaster.
    pub fn new(buffer: Arc<TransformBuffer>) -> Self {
        Self { buffer }
    }

    /// Broadcast a static transform.
    pub fn send_transform(&self, transform: TransformStamped) {
        debug!(
            parent = %transform.header.frame_id,
            child = %transform.child_frame_id,
            "Broadcasting static transform"
        );
        self.buffer.set_transform(transform, true);
    }

    /// Broadcast multiple static transforms.
    pub fn send_transforms(&self, transforms: Vec<TransformStamped>) {
        for tf in transforms {
            self.send_transform(tf);
        }
    }
}

/// Transform listener for looking up transforms.
pub struct TransformListener {
    buffer: Arc<TransformBuffer>,
}

impl TransformListener {
    /// Create a new transform listener.
    pub fn new(buffer: Arc<TransformBuffer>) -> Self {
        Self { buffer }
    }

    /// Look up a transform.
    pub fn lookup_transform(
        &self,
        target_frame: &str,
        source_frame: &str,
        time: Option<Timestamp>,
    ) -> Ros2Result<TransformStamped> {
        self.buffer.lookup_transform(target_frame, source_frame, time)
    }

    /// Check if a transform is available.
    pub fn can_transform(&self, target_frame: &str, source_frame: &str) -> bool {
        self.buffer.can_transform(target_frame, source_frame)
    }

    /// Get all known frames.
    pub fn all_frames(&self) -> Vec<String> {
        self.buffer.all_frames()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_vector3() {
        let v = Vector3::new(1.0, 2.0, 3.0);
        assert_eq!(v.x, 1.0);
        assert_eq!(v.y, 2.0);
        assert_eq!(v.z, 3.0);
    }

    #[test]
    fn test_quaternion_identity() {
        let q = Quaternion::identity();
        assert_eq!(q.w, 1.0);
        assert_eq!(q.x, 0.0);
        assert_eq!(q.y, 0.0);
        assert_eq!(q.z, 0.0);
    }

    #[test]
    fn test_quaternion_from_rpy() {
        // Zero rotation should give identity
        let q = Quaternion::from_rpy(0.0, 0.0, 0.0);
        assert!((q.w - 1.0).abs() < 1e-10);
    }

    #[test]
    fn test_transform_identity() {
        let tf = Transform::identity();
        assert_eq!(tf.translation.x, 0.0);
        assert_eq!(tf.rotation.w, 1.0);
    }

    #[test]
    fn test_transform_buffer_static() {
        let buffer = TransformBuffer::default();

        let tf = TransformStamped::new(
            "map",
            "odom",
            Transform::from_xy_yaw(1.0, 2.0, 0.5),
        );

        buffer.set_transform(tf, true);

        assert!(buffer.can_transform("map", "odom"));

        let result = buffer.lookup_transform("map", "odom", None).unwrap();
        assert_eq!(result.header.frame_id, "map");
        assert_eq!(result.child_frame_id, "odom");
    }

    #[test]
    fn test_transform_buffer_dynamic() {
        let buffer = TransformBuffer::default();

        for i in 0..5 {
            let tf = TransformStamped::new(
                "odom",
                "base_link",
                Transform::from_xy_yaw(i as f64, 0.0, 0.0),
            );
            buffer.set_transform(tf, false);
        }

        // Should get latest
        let result = buffer.lookup_transform("odom", "base_link", None).unwrap();
        assert_eq!(result.transform.translation.x, 4.0);
    }

    #[test]
    fn test_broadcaster_listener() {
        let buffer = Arc::new(TransformBuffer::default());

        let broadcaster = TransformBroadcaster::new(buffer.clone());
        let listener = TransformListener::new(buffer.clone());

        broadcaster.send_transform(TransformStamped::new(
            "world",
            "robot",
            Transform::from_xy_yaw(5.0, 3.0, 1.57),
        ));

        assert!(listener.can_transform("world", "robot"));

        let tf = listener.lookup_transform("world", "robot", None).unwrap();
        assert_eq!(tf.transform.translation.x, 5.0);
        assert_eq!(tf.transform.translation.y, 3.0);
    }

    #[test]
    fn test_all_frames() {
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
        assert!(frames.contains(&"map".to_string()));
        assert!(frames.contains(&"odom".to_string()));
        assert!(frames.contains(&"base_link".to_string()));
    }
}
