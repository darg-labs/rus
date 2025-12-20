//! Common types for ROS 2 compatibility.

use serde::{Deserialize, Serialize};
use std::time::Duration;

/// ROS 2 message header.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Header {
    /// Timestamp.
    pub stamp: Timestamp,
    /// Coordinate frame ID.
    pub frame_id: String,
}

impl Default for Header {
    fn default() -> Self {
        Self {
            stamp: Timestamp::now(),
            frame_id: String::new(),
        }
    }
}

impl Header {
    /// Create a header with the current time.
    pub fn now(frame_id: impl Into<String>) -> Self {
        Self {
            stamp: Timestamp::now(),
            frame_id: frame_id.into(),
        }
    }
}

/// ROS 2 timestamp (seconds + nanoseconds).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default)]
pub struct Timestamp {
    /// Seconds since epoch.
    pub sec: i32,
    /// Nanoseconds component.
    pub nanosec: u32,
}

impl Timestamp {
    /// Create a timestamp for the current time.
    pub fn now() -> Self {
        use std::time::SystemTime;
        let duration = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default();
        Self {
            sec: duration.as_secs() as i32,
            nanosec: duration.subsec_nanos(),
        }
    }

    /// Create from a Duration.
    pub fn from_duration(d: Duration) -> Self {
        Self {
            sec: d.as_secs() as i32,
            nanosec: d.subsec_nanos(),
        }
    }

    /// Convert to Duration.
    pub fn to_duration(&self) -> Duration {
        Duration::new(self.sec as u64, self.nanosec)
    }
}

/// ROS 2 node information.
#[derive(Debug, Clone)]
pub struct NodeInfo {
    /// Fully qualified node name.
    pub name: String,
    /// Node namespace.
    pub namespace: String,
    /// List of published topics.
    pub publishers: Vec<TopicInfo>,
    /// List of subscribed topics.
    pub subscribers: Vec<TopicInfo>,
    /// List of services.
    pub services: Vec<ServiceInfo>,
    /// List of action servers.
    pub action_servers: Vec<ActionInfo>,
    /// List of action clients.
    pub action_clients: Vec<ActionInfo>,
}

/// Topic information.
#[derive(Debug, Clone)]
pub struct TopicInfo {
    /// Topic name.
    pub name: String,
    /// Message type.
    pub type_name: String,
}

/// Service information.
#[derive(Debug, Clone)]
pub struct ServiceInfo {
    /// Service name.
    pub name: String,
    /// Service type.
    pub type_name: String,
}

/// Action information.
#[derive(Debug, Clone)]
pub struct ActionInfo {
    /// Action name.
    pub name: String,
    /// Action type.
    pub type_name: String,
}

/// Goal status values (matches ROS 2 action_msgs/msg/GoalStatus).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum GoalStatus {
    /// Unknown status.
    Unknown = 0,
    /// Goal accepted but not yet executing.
    Accepted = 1,
    /// Goal is currently being executed.
    Executing = 2,
    /// Goal was cancelled.
    Canceling = 3,
    /// Goal succeeded.
    Succeeded = 4,
    /// Goal was canceled.
    Canceled = 5,
    /// Goal was aborted.
    Aborted = 6,
}

impl Default for GoalStatus {
    fn default() -> Self {
        Self::Unknown
    }
}

impl std::fmt::Display for GoalStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unknown => write!(f, "UNKNOWN"),
            Self::Accepted => write!(f, "ACCEPTED"),
            Self::Executing => write!(f, "EXECUTING"),
            Self::Canceling => write!(f, "CANCELING"),
            Self::Succeeded => write!(f, "SUCCEEDED"),
            Self::Canceled => write!(f, "CANCELED"),
            Self::Aborted => write!(f, "ABORTED"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_timestamp_now() {
        let ts = Timestamp::now();
        assert!(ts.sec > 0);
    }

    #[test]
    fn test_header_default() {
        let header = Header::default();
        assert!(header.frame_id.is_empty());
    }

    #[test]
    fn test_goal_status_display() {
        assert_eq!(GoalStatus::Executing.to_string(), "EXECUTING");
        assert_eq!(GoalStatus::Succeeded.to_string(), "SUCCEEDED");
    }
}
