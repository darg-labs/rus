//! Quality of Service (QoS) profiles for ROS 2 compatibility.
//!
//! Maps internal QoS settings to ROS 2 / DDS QoS policies.

use serde::{Deserialize, Serialize};
use std::time::Duration;

/// QoS reliability policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Reliability {
    /// Best effort delivery (may lose messages).
    BestEffort,
    /// Reliable delivery (guaranteed, may block).
    #[default]
    Reliable,
}

/// QoS durability policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Durability {
    /// No durability (late joiners don't get old messages).
    #[default]
    Volatile,
    /// Transient local (late joiners get last N messages).
    TransientLocal,
}

/// QoS history policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum History {
    /// Keep last N samples.
    #[default]
    KeepLast,
    /// Keep all samples.
    KeepAll,
}

/// QoS liveliness policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Liveliness {
    /// Automatic liveliness.
    #[default]
    Automatic,
    /// Manual by node.
    ManualByNode,
    /// Manual by topic.
    ManualByTopic,
}

/// Complete QoS profile.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QosProfile {
    /// Reliability policy.
    pub reliability: Reliability,
    /// Durability policy.
    pub durability: Durability,
    /// History policy.
    pub history: History,
    /// History depth (for KeepLast).
    pub depth: usize,
    /// Liveliness policy.
    pub liveliness: Liveliness,
    /// Deadline (how often data must be published).
    pub deadline: Option<Duration>,
    /// Lifespan (how long data is valid).
    pub lifespan: Option<Duration>,
    /// Liveliness lease duration.
    pub liveliness_lease: Option<Duration>,
}

impl Default for QosProfile {
    fn default() -> Self {
        Self {
            reliability: Reliability::default(),
            durability: Durability::default(),
            history: History::default(),
            depth: 10,
            liveliness: Liveliness::default(),
            deadline: None,
            lifespan: None,
            liveliness_lease: None,
        }
    }
}

impl QosProfile {
    /// Create a new QoS profile with defaults.
    pub fn new() -> Self {
        Self::default()
    }

    /// Sensor data QoS preset.
    pub fn sensor_data() -> Self {
        Self {
            reliability: Reliability::BestEffort,
            durability: Durability::Volatile,
            history: History::KeepLast,
            depth: 5,
            ..Default::default()
        }
    }

    /// Parameters QoS preset.
    pub fn parameters() -> Self {
        Self {
            reliability: Reliability::Reliable,
            durability: Durability::TransientLocal,
            history: History::KeepLast,
            depth: 1000,
            ..Default::default()
        }
    }

    /// Services QoS preset.
    pub fn services() -> Self {
        Self {
            reliability: Reliability::Reliable,
            durability: Durability::Volatile,
            history: History::KeepLast,
            depth: 10,
            ..Default::default()
        }
    }

    /// Create from a preset.
    pub fn from_preset(preset: QosPreset) -> Self {
        preset.to_profile()
    }

    /// Set reliability policy.
    pub fn reliability(mut self, reliability: Reliability) -> Self {
        self.reliability = reliability;
        self
    }

    /// Set durability policy.
    pub fn durability(mut self, durability: Durability) -> Self {
        self.durability = durability;
        self
    }

    /// Set history policy.
    pub fn history(mut self, history: History) -> Self {
        self.history = history;
        self
    }

    /// Set history depth.
    pub fn depth(mut self, depth: usize) -> Self {
        self.depth = depth;
        self
    }

    /// Set deadline.
    pub fn deadline(mut self, deadline: Duration) -> Self {
        self.deadline = Some(deadline);
        self
    }

    /// Set lifespan.
    pub fn lifespan(mut self, lifespan: Duration) -> Self {
        self.lifespan = Some(lifespan);
        self
    }

    /// Set liveliness policy.
    pub fn liveliness(mut self, liveliness: Liveliness) -> Self {
        self.liveliness = liveliness;
        self
    }

    /// Set liveliness lease duration.
    pub fn liveliness_lease(mut self, lease: Duration) -> Self {
        self.liveliness_lease = Some(lease);
        self
    }

    /// Check if this QoS profile is compatible with another.
    ///
    /// A publisher's QoS is compatible with a subscriber's QoS if:
    /// - Publisher reliability >= subscriber reliability
    /// - Publisher durability >= subscriber durability
    pub fn is_compatible_with(&self, other: &QosProfile) -> bool {
        // Reliability compatibility
        let reliability_ok = match (self.reliability, other.reliability) {
            (Reliability::Reliable, _) => true, // Reliable can serve anyone
            (Reliability::BestEffort, Reliability::BestEffort) => true,
            (Reliability::BestEffort, Reliability::Reliable) => false,
        };

        // Durability compatibility
        let durability_ok = match (self.durability, other.durability) {
            (Durability::TransientLocal, _) => true, // TransientLocal can serve anyone
            (Durability::Volatile, Durability::Volatile) => true,
            (Durability::Volatile, Durability::TransientLocal) => false,
        };

        reliability_ok && durability_ok
    }
}

/// Preset QoS profiles matching ROS 2 presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum QosPreset {
    /// Default QoS for most topics.
    #[default]
    Default,
    /// Sensor data (best effort, volatile).
    SensorData,
    /// Service communication (reliable).
    Services,
    /// Parameter events.
    Parameters,
    /// System default (matches rmw defaults).
    SystemDefault,
    /// Keep all history.
    KeepAll,
}

impl QosPreset {
    /// Convert preset to QoS profile.
    pub fn to_profile(self) -> QosProfile {
        match self {
            Self::Default => QosProfile::default(),

            Self::SensorData => QosProfile::sensor_data(),

            Self::Services => QosProfile::services(),

            Self::Parameters => QosProfile::parameters(),

            Self::SystemDefault => QosProfile::default(),

            Self::KeepAll => QosProfile {
                history: History::KeepAll,
                ..Default::default()
            },
        }
    }
}

impl From<QosPreset> for QosProfile {
    fn from(preset: QosPreset) -> Self {
        preset.to_profile()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_qos_default() {
        let qos = QosProfile::default();
        assert_eq!(qos.reliability, Reliability::Reliable);
        assert_eq!(qos.durability, Durability::Volatile);
        assert_eq!(qos.depth, 10);
    }

    #[test]
    fn test_qos_builder() {
        let qos = QosProfile::new()
            .reliability(Reliability::BestEffort)
            .durability(Durability::TransientLocal)
            .history(History::KeepLast)
            .depth(100);

        assert_eq!(qos.reliability, Reliability::BestEffort);
        assert_eq!(qos.durability, Durability::TransientLocal);
        assert_eq!(qos.history, History::KeepLast);
        assert_eq!(qos.depth, 100);
    }

    #[test]
    fn test_qos_preset() {
        let sensor = QosPreset::SensorData.to_profile();
        assert_eq!(sensor.reliability, Reliability::BestEffort);

        let service = QosPreset::Services.to_profile();
        assert_eq!(service.reliability, Reliability::Reliable);
    }

    #[test]
    fn test_qos_compatibility() {
        let reliable = QosProfile::default().reliability(Reliability::Reliable);
        let best_effort = QosProfile::default().reliability(Reliability::BestEffort);

        // Reliable can serve best effort
        assert!(reliable.is_compatible_with(&best_effort));
        // Best effort cannot serve reliable
        assert!(!best_effort.is_compatible_with(&reliable));
    }
}
