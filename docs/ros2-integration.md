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

**Recommended follow-up:** migrate `crates/rus-ros2` to
[`ros2_rust`/rclrs](https://github.com/ros2-rust/ros2_rust) (the official Rust
bindings maintained by the ROS 2 Rust WG). rclrs is built from source inside a
colcon workspace alongside the ROS 2 install and is the long-term path. The
`r2r` feature can stay around as a lighter alternative when interop is fixed.

Until then, the cross-language bridge for a Nav2 embodied demo can use a Python
relay (`rclpy` subscribes to a JSON-over-IPC plan stream emitted by GROUND and
publishes Nav2 goals), keeping the Rust planner core unchanged.
