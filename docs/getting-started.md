# Getting Started

This guide walks you through building the runtime and running your first task on a ROS 2 network.

## Prerequisites

- **Rust toolchain**: 1.89+ (install via [rustup](https://rustup.rs))
- **ROS 2**: Humble or Iron with `ros-base` packages
- **clingo**: 5.6+ (for ASP solving, optional for basic usage)

### System dependencies

Ubuntu 22.04:

```bash
sudo apt update
sudo apt install -y build-essential libssl-dev pkg-config
```

macOS:

```bash
brew install openssl pkg-config
```

## Installation

### From source

```bash
git clone https://github.com/governor-labs/rus.git
cd rus
cargo build --release
```

The binary is located at `target/release/rus-runtime`.

### Verify installation

```bash
./target/release/rus-runtime --version
```

## Quick start

### 1. Source your ROS 2 environment

```bash
source /opt/ros/humble/setup.bash
```

### 2. Create a minimal configuration

Create `robot.toml` in your working directory:

```toml
[runtime]
name = "my_robot"
ros_domain_id = 0

[components]
# Components will be added as you build skills

[ros_bridge]
expose_lifecycle = true
expose_parameters = true
```

### 3. Start the runtime

```bash
./target/release/rus-runtime --config robot.toml
```

### 4. Verify ROS connectivity

In another terminal:

```bash
source /opt/ros/humble/setup.bash
ros2 node list
# Should show: /my_robot

ros2 lifecycle list /my_robot
# Should show lifecycle states
```

## Running your first skill

### Register a built-in skill

The runtime includes basic skills for testing. Enable them in your config:

```toml
[skills]
enable_builtins = ["echo", "wait"]
```

### Invoke via ROS action

```bash
# List available actions
ros2 action list

# Send a goal to the echo skill
ros2 action send_goal /my_robot/skill/echo rus_msgs/action/SkillExecution \
  "{skill_name: 'echo', input_json: '{\"message\": \"Hello, RUS!\"}'}"
```

### Invoke via internal API

If you're building a component inside the runtime:

```rust
let handle = skill_manager
    .invoke("echo", json!({"message": "Hello from component"}))
    .await?;

let result = handle.result().await?;
println!("Echo returned: {}", result);
```

## Project structure

A typical project layout:

```
my_robot/
├── robot.toml              # Runtime configuration
├── skills/                 # Custom skill implementations
│   └── my_skill.rs
├── domains/                # ASP domain models (optional)
│   └── warehouse.lp
└── models/                 # Learned model artifacts (optional)
    └── intent_adapter_v1/
```

## Next steps

- [Architecture Overview](architecture.md) - Understand the component model
- [Configuration Reference](configuration.md) - Full `robot.toml` documentation
- [Skills and Plans](skills-and-plans.md) - Define custom skills
- [Security](security.md) - Enable SROS2 and production hardening

## Troubleshooting

### Runtime fails to start

**DDS discovery issues**: Ensure `ROS_DOMAIN_ID` matches between runtime and other nodes.

```bash
export ROS_DOMAIN_ID=0
```

**Missing ROS libraries**: Verify your ROS 2 environment is sourced before starting the runtime.

### Lifecycle transitions fail

Check that required components are properly configured. View diagnostics:

```bash
ros2 topic echo /my_robot/diagnostics
```

### Skills not appearing

Ensure skills are registered in `robot.toml` under the `[skills]` section and the runtime has been restarted.
