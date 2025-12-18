//! Message trait for typed messages on the internal bus.

use serde::{de::DeserializeOwned, Serialize};

/// Marker trait for messages that can be sent over topics.
///
/// All types sent over the internal message bus must implement this trait.
/// The trait ensures messages are:
/// - Thread-safe (`Send + Sync`)
/// - Cloneable (for multi-subscriber scenarios)
/// - Serializable (for bridging to ROS and logging)
///
/// # Example
///
/// ```ignore
/// use rus_core::Message;
/// use serde::{Serialize, Deserialize};
///
/// #[derive(Clone, Serialize, Deserialize)]
/// struct Velocity {
///     linear: f64,
///     angular: f64,
/// }
///
/// impl Message for Velocity {
///     const TYPE_ID: &'static str = "my_robot/Velocity";
///     const ROS_TYPE: Option<&'static str> = Some("geometry_msgs/msg/Twist");
/// }
/// ```
///
/// Or use the derive macro:
///
/// ```ignore
/// use rus_derive::Message;
///
/// #[derive(Clone, Serialize, Deserialize, Message)]
/// #[message(type_id = "my_robot/Velocity", ros_type = "geometry_msgs/msg/Twist")]
/// struct Velocity {
///     linear: f64,
///     angular: f64,
/// }
/// ```
pub trait Message: Send + Sync + Clone + Serialize + DeserializeOwned + 'static {
    /// Unique message type identifier for schema validation.
    ///
    /// Convention: `package_name/MessageName`
    const TYPE_ID: &'static str;

    /// Optional ROS message type mapping for bridging.
    ///
    /// When set, the ROS bridge will use this type for serialization
    /// when exposing this topic to ROS.
    ///
    /// Convention: `package_name/msg/MessageName`
    const ROS_TYPE: Option<&'static str> = None;
}

// Implement Message for common primitive types
impl Message for () {
    const TYPE_ID: &'static str = "std/Unit";
}

impl Message for bool {
    const TYPE_ID: &'static str = "std/Bool";
    const ROS_TYPE: Option<&'static str> = Some("std_msgs/msg/Bool");
}

impl Message for i32 {
    const TYPE_ID: &'static str = "std/Int32";
    const ROS_TYPE: Option<&'static str> = Some("std_msgs/msg/Int32");
}

impl Message for i64 {
    const TYPE_ID: &'static str = "std/Int64";
    const ROS_TYPE: Option<&'static str> = Some("std_msgs/msg/Int64");
}

impl Message for f32 {
    const TYPE_ID: &'static str = "std/Float32";
    const ROS_TYPE: Option<&'static str> = Some("std_msgs/msg/Float32");
}

impl Message for f64 {
    const TYPE_ID: &'static str = "std/Float64";
    const ROS_TYPE: Option<&'static str> = Some("std_msgs/msg/Float64");
}

impl Message for String {
    const TYPE_ID: &'static str = "std/String";
    const ROS_TYPE: Option<&'static str> = Some("std_msgs/msg/String");
}

impl<T: Message> Message for Vec<T> {
    const TYPE_ID: &'static str = "std/Vec";
}

impl<T: Message> Message for Option<T> {
    const TYPE_ID: &'static str = "std/Option";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_primitive_messages() {
        assert_eq!(bool::TYPE_ID, "std/Bool");
        assert_eq!(bool::ROS_TYPE, Some("std_msgs/msg/Bool"));

        assert_eq!(f64::TYPE_ID, "std/Float64");
        assert_eq!(String::TYPE_ID, "std/String");
    }

    #[test]
    fn test_unit_message() {
        assert_eq!(<()>::TYPE_ID, "std/Unit");
        assert_eq!(<()>::ROS_TYPE, None);
    }
}
