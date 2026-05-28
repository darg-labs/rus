//! Bridge GROUND plans → Nav2 goal poses.
//!
//! Reads a GROUND-produced plan JSON (see `rus-neuroplan::GroundResult`) from a
//! path provided in `--plan` (or `RUS_PLAN_PATH`), maps each action term to a
//! `geometry_msgs/PoseStamped` via a static `location → pose` config, and
//! publishes goals sequentially on `/goal_pose`. After each publish it waits
//! for either `--per-goal-secs` to elapse, or future versions, a Nav2
//! `goal_reached` event.
//!
//! ```bash
//! source /opt/ros/jazzy/setup.bash
//! source /home/dipankar/Code/ros2_ws/install/setup.bash
//! ros2 run rus_nav2_bridge plan_to_nav2 -- /tmp/plan.json
//! ```

use anyhow::{anyhow, Error, Result};
use geometry_msgs::msg::PoseStamped;
use rclrs::*;
use serde::Deserialize;
use std::collections::HashMap;

/// What `rus-neuroplan` writes (subset we care about).
#[derive(Debug, Deserialize)]
struct GroundResult {
    plan_steps: Vec<PlanStep>,
}

#[derive(Debug, Deserialize)]
struct PlanStep {
    action: String,
    #[allow(dead_code)]
    time: u32,
}

/// Static map from symbolic location name to (x, y) in the map frame.
/// In a deployment this would come from a config file alongside the SLAM map;
/// for the sim demo we hardcode a small warehouse layout.
fn locations() -> HashMap<&'static str, (f64, f64)> {
    let mut m = HashMap::new();
    m.insert("depot", (0.0, 0.0));
    m.insert("a", (2.0, 0.0));
    m.insert("b", (2.0, 2.0));
    m.insert("c", (0.0, 2.0));
    m
}

/// Extract the destination location from an action term, if any.
///
/// Recognized forms (from the warehouse domain in `rus-bench`):
///   - `move(r1, depot, b)` → destination = `b`
///   - `unload(r1, p1, b)` → destination = `b` (deliver here)
///   - `load(...)` / `pick(...)` → return None (no movement to publish)
fn destination_of(action: &str) -> Option<String> {
    let (head, args) = action.split_once('(')?;
    let args = args.strip_suffix(')')?;
    let parts: Vec<&str> = args.split(',').map(str::trim).collect();
    match head {
        "move" if parts.len() == 3 => Some(parts[2].to_string()),
        "unload" if parts.len() == 3 => Some(parts[2].to_string()),
        _ => None,
    }
}

fn main() -> Result<(), Error> {
    // Plan path: positional arg, or env var, or default.
    let args: Vec<String> = std::env::args().skip(1).collect();
    let plan_path = args
        .iter()
        .find(|a| !a.starts_with('-'))
        .cloned()
        .or_else(|| std::env::var("RUS_PLAN_PATH").ok())
        .unwrap_or_else(|| "/tmp/plan.json".to_string());

    let plan_json = std::fs::read_to_string(&plan_path)
        .map_err(|e| anyhow!("failed to read plan from {plan_path}: {e}"))?;
    let plan: GroundResult = serde_json::from_str(&plan_json)?;
    let locs = locations();

    let context = Context::default_from_env()?;
    let executor = context.create_basic_executor();
    let node = executor.create_node("rus_plan_to_nav2")?;
    let publisher = node.create_publisher::<PoseStamped>("/goal_pose")?;

    let per_goal_secs: u64 = std::env::var("RUS_PER_GOAL_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(10);

    eprintln!(
        "[plan_to_nav2] loaded plan with {} step(s) from {}; pacing {} s/goal",
        plan.plan_steps.len(),
        plan_path,
        per_goal_secs
    );

    for step in &plan.plan_steps {
        let Some(loc) = destination_of(&step.action) else {
            eprintln!("[plan_to_nav2] t={} skip (no destination): {}", step.time, step.action);
            continue;
        };
        let Some(&(x, y)) = locs.get(loc.as_str()) else {
            eprintln!(
                "[plan_to_nav2] t={} skip (unknown location {loc:?} in action {})",
                step.time, step.action
            );
            continue;
        };
        let mut msg = PoseStamped::default();
        msg.header.frame_id = "map".to_string();
        msg.pose.position.x = x;
        msg.pose.position.y = y;
        msg.pose.orientation.w = 1.0;
        publisher.publish(&msg)?;
        eprintln!(
            "[plan_to_nav2] t={} -> /goal_pose ({:.2}, {:.2}) for {}",
            step.time, x, y, step.action
        );
        std::thread::sleep(std::time::Duration::from_secs(per_goal_secs));
    }

    eprintln!("[plan_to_nav2] plan completed; {} step(s) published", plan.plan_steps.len());
    Ok(())
}
