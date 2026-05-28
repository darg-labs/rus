# ROS 2 Integration

This document records the **verified** ROS 2 install path for the runtime, the
state of the Rust ↔ ROS 2 bindings on this codebase, and the remaining work.

## Verified install (Ubuntu 24.04 Noble, ROS 2 Jazzy Jalisco)

```bash
# 1. Universe + ROS 2 apt repo
sudo apt update && sudo apt install -y software-properties-common curl
sudo add-apt-repository universe -y
sudo curl -sSL https://raw.githubusercontent.com/ros/rosdistro/master/ros.key \
  -o /usr/share/keyrings/ros-archive-keyring.gpg
echo "deb [arch=$(dpkg --print-architecture) signed-by=/usr/share/keyrings/ros-archive-keyring.gpg] \
http://packages.ros.org/ros2/ubuntu noble main" \
  | sudo tee /etc/apt/sources.list.d/ros2.list >/dev/null
sudo apt update

# 2. ROS 2 desktop + Nav2 + DDS + Rust-bindings dev deps
sudo apt install -y ros-jazzy-desktop ros-jazzy-nav2-bringup \
  ros-jazzy-rmw-cyclonedds-cpp \
  python3-colcon-common-extensions python3-rosdep python3-vcstool \
  git cmake build-essential pkg-config libclang-dev clang

sudo rosdep init 2>/dev/null || true
rosdep update
```

After install:

```bash
source /opt/ros/jazzy/setup.bash
export RMW_IMPLEMENTATION=rmw_cyclonedds_cpp     # needed for graph visibility
cargo build -p rus-ros2 --example nav2_goal --features ros2
```

## State of the Rust ↔ ROS 2 bindings

`crates/rus-ros2` has the previous stub layer (`features = ["stub"]`, default)
and now a real-ROS-2 path gated by `features = ["ros2"]` that pulls
[`r2r`](https://crates.io/crates/r2r) 0.9.5. The example
`crates/rus-ros2/examples/nav2_goal.rs` exercises this path.

**Working:**
- `r2r` builds cleanly against ROS 2 Jazzy (libclang is wired up; first build
  ~2 min for the bindgen step).
- `r2r::Node::create` succeeds, publishers create, and `publish()` returns Ok.
- Under `RMW_IMPLEMENTATION=rmw_cyclonedds_cpp`, the published topic appears in
  `ros2 topic list` from another shell.

**Open issue:**
- With r2r 0.9.5 + Jazzy, **data published from r2r does not reach non-r2r
  subscribers** (`ros2 topic echo`, `rclpy`). CLI ↔ CLI under the same Cyclone
  DDS works (verified with `ros2 topic pub` ↔ `ros2 topic echo`), so DDS itself
  is healthy. The mismatch is in r2r's interop with the rosidl typesupport on
  Jazzy — r2r was developed primarily against Iron.

## rclrs migration (working)

`r2r` is preserved for reference but the active path is
[ros2_rust](https://github.com/ros2-rust/ros2_rust)/rclrs, built in a colcon
workspace at `~/Code/ros2_ws/`.

### Setup (verified on Ubuntu 24.04 + ROS 2 Jazzy)

```bash
# colcon plugins (no sudo; install into user site)
pip install --user --break-system-packages colcon-cargo colcon-ros-cargo
cargo install cargo-ament-build

# clone ros2_rust + Jazzy companion repos
mkdir -p ~/Code/ros2_ws/src && cd ~/Code/ros2_ws
git clone --depth 1 https://github.com/ros2-rust/ros2_rust.git src/ros2_rust
vcs import src < src/ros2_rust/ros2_rust_jazzy.repos

# symlink the rus_nav2_bridge colcon package into the workspace
ln -s /home/dipankar/Code/rus/colcon_packages/rus_nav2_bridge src/rus_nav2_bridge

# build (≈7 min for ros2_rust + ≈30 s for the bridge)
source /opt/ros/jazzy/setup.bash
colcon build
```

### Verified: rclrs delivers to non-rclrs subscribers

This is the test r2r 0.9.5 *failed*. With Cyclone DDS:

```bash
source /opt/ros/jazzy/setup.bash
source ~/Code/ros2_ws/install/setup.bash
export RMW_IMPLEMENTATION=rmw_cyclonedds_cpp
ros2 run rus_nav2_bridge nav2_goal &
ros2 topic echo /goal_pose --once
# → prints the published PoseStamped (frame_id=map, position=(2,1)). ✓
```

### Plan → Nav2 bridge

`rus_nav2_bridge::plan_to_nav2` consumes a GROUND `GroundResult` JSON
(produced by `cargo run -p rus-neuroplan --example ground_demo` etc.), maps
each `move(_, _, to)` and `unload(_, _, to)` action term to a goal pose via a
static `location → (x, y)` config, and publishes goals sequentially on
`/goal_pose`. Pacing is configurable via `RUS_PER_GOAL_SECS`.

### Full TurtleBot 4 sim demo — VERIFIED

Once `ros-jazzy-turtlebot4-simulator`, `ros-jazzy-ros-gz`, and
`ros-jazzy-nav2-minimal-tb4-sim` are installed, the end-to-end demo is:

```bash
# Shell 1: all-in-one launch (Gazebo Harmonic + TB4 + Nav2 stack).
source /opt/ros/jazzy/setup.bash
source /home/dipankar/Code/ros2_ws/install/setup.bash
export RMW_IMPLEMENTATION=rmw_cyclonedds_cpp
ros2 launch nav2_bringup tb4_simulation_launch.py headless:=True use_rviz:=False

# Wait for `bt_navigator`, `controller_server`, `planner_server`, `amcl` to come up.
# Then set the initial AMCL pose:
ros2 topic pub --once /initialpose geometry_msgs/msg/PoseWithCovarianceStamped \
  '{header: {frame_id: map}, pose: {pose: {position: {x: 0.0, y: 0.0}, orientation: {w: 1.0}}}}'

# Shell 2: drive Nav2 from a GROUND plan via the rclrs bridge.
source /opt/ros/jazzy/setup.bash
source /home/dipankar/Code/ros2_ws/install/setup.bash
export RMW_IMPLEMENTATION=rmw_cyclonedds_cpp
RUS_PER_GOAL_SECS=7 ros2 run rus_nav2_bridge plan_to_nav2 plan.json
```

**Observed (verified 2026-05-28):** Nav2 fully comes up (bt_navigator,
controller_server, planner_server, amcl, costmaps, behavior server, bridges).
`plan_to_nav2` publishes the goal sequence on `/goal_pose`; Nav2 plans and
commands the robot on `/cmd_vel` (191 messages in a 15 s window, with linear
velocity ramping from 0.028 → 0.075 m/s and matching angular adjustments). The
GROUND symbolic plan drives a Gazebo-simulated TurtleBot 4 through Nav2 over
real ROS 2 — the deployable embodied demo Paper 1 calls for.
