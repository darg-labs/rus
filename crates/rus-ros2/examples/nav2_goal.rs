//! Publish a Nav2 goal pose on `/goal_pose` via real ROS 2 (r2r).
//!
//! ```bash
//! source /opt/ros/jazzy/setup.bash
//! export RMW_IMPLEMENTATION=rmw_cyclonedds_cpp  # required for graph visibility
//! cargo run -p rus-ros2 --example nav2_goal --features ros2
//! ```
//!
//! ## Status (2026-05-28, Jazzy + r2r 0.9.5)
//!
//! - The example **builds and runs**; `publish()` succeeds and the `/goal_pose`
//!   topic appears in `ros2 topic list`, so r2r links and registers correctly
//!   against the installed ROS 2 Jazzy and links rmw_implementation dynamically
//!   (the host can pick the RMW at runtime via `RMW_IMPLEMENTATION`).
//! - **Open issue:** with r2r 0.9.5 + Jazzy, published data does not reach
//!   non-r2r subscribers (`ros2 topic echo`, `rclpy`) even when both sides use
//!   the same RMW. CLI-to-CLI Cyclone is healthy, so the issue is in the r2r
//!   binding's interop with the rosidl typesupport on Jazzy. r2r was developed
//!   primarily against Iron; full Jazzy support likely needs a newer r2r release
//!   or migration to `ros2_rust`/rclrs (colcon-built).
//!
//! This file documents the working install + build path; full bidirectional
//! Nav2 control is a follow-up (rclrs migration).

use r2r::geometry_msgs::msg::PoseStamped;
use r2r::QosProfile;
use std::time::Duration;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let ctx = r2r::Context::create()?;
    let mut node = r2r::Node::create(ctx, "rus_nav2_goal", "")?;
    let publisher =
        node.create_publisher::<PoseStamped>("/goal_pose", QosProfile::default())?;

    let mut goal = PoseStamped::default();
    goal.header.frame_id = "map".to_string();
    goal.pose.position.x = 2.0;
    goal.pose.position.y = 1.0;
    goal.pose.orientation.w = 1.0;

    // Publish at 1 Hz for ~8 s so DDS discovery completes and late subscribers
    // (e.g. `ros2 topic echo`, or Nav2 itself starting) reliably see the goal.
    for i in 0..8 {
        publisher.publish(&goal)?;
        eprintln!(
            "[rus-ros2] published Nav2 goal {} on /goal_pose ({:.1}, {:.1}, frame=map)",
            i, goal.pose.position.x, goal.pose.position.y
        );
        node.spin_once(Duration::from_secs(1));
    }
    Ok(())
}
