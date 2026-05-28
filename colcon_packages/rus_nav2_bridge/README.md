# rus_nav2_bridge

A small `ros2_rust`/rclrs colcon package that bridges GROUND-emitted symbolic plans
to Nav2 by publishing `geometry_msgs/PoseStamped` goals on `/goal_pose`.

## Why this exists (not part of the cargo workspace)

ROS 2 Rust bindings need colcon-generated message crates (e.g. `geometry_msgs`),
so the canonical workflow for an `rclrs` binary is to build it *as a colcon
package* via `cargo-ament-build`, not via plain `cargo build`. This package
therefore lives outside the main `rus` cargo workspace but inside this repo for
version control. It is symlinked into the user's colcon workspace at build time.

## Setup

```bash
# Once: ROS 2 + ros2_rust workspace at ~/Code/ros2_ws/ (see docs/ros2-integration.md).
ln -s /home/dipankar/Code/rus/colcon_packages/rus_nav2_bridge \
      /home/dipankar/Code/ros2_ws/src/rus_nav2_bridge

cd /home/dipankar/Code/ros2_ws
source /opt/ros/jazzy/setup.bash
colcon build --packages-select rus_nav2_bridge
source install/setup.bash
```

## Binaries

- **`nav2_goal`** — minimal `/goal_pose` publisher; the critical-path test that
  rclrs delivers data to non-rclrs subscribers (the bug r2r 0.9.5 has on Jazzy).
  Verify in another shell with `ros2 topic echo /goal_pose`.
- **`plan_to_nav2`** — reads a GROUND plan JSON (`rus-neuroplan::GroundResult`),
  maps each `move`/`unload` action term to a Nav2 goal pose via a static
  `location → (x, y)` config, and publishes goals sequentially on `/goal_pose`.

## Run

```bash
# Minimal verification
ros2 run rus_nav2_bridge nav2_goal &
ros2 topic echo /goal_pose

# Plan-driven
ros2 run rus_nav2_bridge plan_to_nav2 /tmp/plan.json
# or:
RUS_PLAN_PATH=/tmp/plan.json RUS_PER_GOAL_SECS=5 ros2 run rus_nav2_bridge plan_to_nav2
```
