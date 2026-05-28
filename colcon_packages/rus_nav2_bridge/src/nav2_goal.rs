//! Minimal Nav2 goal publisher in rclrs.
//!
//! Publishes a single fixed `geometry_msgs/PoseStamped` on `/goal_pose` at 2 Hz.
//! This is the critical-path test that the rclrs migration delivers data to
//! non-rclrs subscribers (which r2r 0.9.5 did NOT) — verify with:
//!
//! ```bash
//! source /opt/ros/jazzy/setup.bash
//! source /home/dipankar/Code/ros2_ws/install/setup.bash
//! ros2 run rus_nav2_bridge nav2_goal &
//! ros2 topic echo /goal_pose
//! ```

use anyhow::{Error, Result};
use geometry_msgs::msg::PoseStamped;
use rclrs::*;

fn main() -> Result<(), Error> {
    let context = Context::default_from_env()?;
    let executor = context.create_basic_executor();
    let node = executor.create_node("rus_nav2_goal")?;
    let publisher = node.create_publisher::<PoseStamped>("/goal_pose")?;

    let mut msg = PoseStamped::default();
    msg.header.frame_id = "map".to_string();
    msg.pose.position.x = 2.0;
    msg.pose.position.y = 1.0;
    msg.pose.orientation.w = 1.0;

    let mut count: u32 = 0;
    while context.ok() {
        publisher.publish(&msg)?;
        eprintln!(
            "[rus_nav2_bridge] published goal {} on /goal_pose ({:.1}, {:.1}, frame=map)",
            count, msg.pose.position.x, msg.pose.position.y
        );
        count += 1;
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    Ok(())
}
